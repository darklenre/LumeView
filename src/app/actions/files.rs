//! File operations: save, export, batch, rename, move, delete, clipboard, print, information and panorama.

use crate::{
    ai_webp,
    app::{
        dialogs::{Delete, Dialog, Panorama, PendingAction, SaveAs},
        messages::Message,
        App,
    },
    backend::{self, Encoding, Error, Format},
    batch,
    i18n::t,
    image_details,
    jobs::Reporter,
    model, platform, save_dialog, save_metadata,
};
use eframe::egui::{self, Vec2};
use image::RgbaImage;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

impl App {
    pub(crate) fn rename(&mut self, name: &str) {
        if let Err(e) = model::validate_filename(name) {
            self.fail(e);
            return;
        }
        let Some(p) = self.document.path.clone() else {
            return;
        };
        let dest = p.with_file_name(name);
        if dest == p {
            return;
        }
        if dest.exists() {
            self.fail(Error::Message("A file with this name already exists. No file was replaced."));
            return;
        }
        let sidecars = model::sidecar_renames(&p, &dest);
        match std::fs::rename(&p, &dest) {
            Ok(()) => {
                for (from, to) in sidecars {
                    // A sidecar that cannot follow keeps its name; the image is already renamed.
                    let _ = std::fs::rename(from, to);
                }
                if let Some(u) = &mut self.document.file_undo {
                    if u.path == p {
                        u.path = dest.clone();
                    }
                }
                self.document.files = model::folder_files(&dest, self.settings.sort);
                self.document.index = self.document.files.iter().position(|f| f == &dest).unwrap_or(0);
                self.document.path = Some(dest);
                self.toast("File renamed. Its content and format were not converted.");
            }
            Err(e) => self.fail(e),
        }
    }
    pub(crate) fn move_file(&mut self, copy: bool) {
        let Some(p) = self.document.path.clone() else {
            return;
        };
        if let Some(dir) = platform::file_dialog()
            .set_title(if copy { "Copy to folder" } else { "Move to folder" })
            .pick_folder()
        {
            let dest = dir.join(p.file_name().unwrap_or_default());
            if dest.exists() {
                self.fail(Error::Message("The destination already exists. No file was replaced."));
                return;
            }
            let result = (|| -> std::io::Result<()> {
                // create_new prevents clobbering a destination created after the check.
                let mut input = std::fs::File::open(&p)?;
                let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(&dest)?;
                std::io::copy(&mut input, &mut output)?;
                output.sync_all()?;
                if !copy {
                    std::fs::remove_file(&p)?;
                }
                Ok(())
            })();
            match result {
                Ok(()) => {
                    if !copy {
                        if let Some(u) = &mut self.document.file_undo {
                            if u.path == p {
                                u.path = dest.clone();
                            }
                        }
                        self.open(dest);
                    }
                    self.toast(if copy { "File copied." } else { "File moved." });
                }
                Err(e) => self.fail(e),
            }
        }
    }
    pub(crate) fn confirm_delete(&mut self, permanent: bool) {
        if self.document.path.is_some() {
            self.feedback.dialog = Some(Dialog::Delete(Delete { permanent, cancel_selected: false }));
        }
    }
    pub(crate) fn delete(&mut self, permanent: bool) {
        if self.confirm_abandon(PendingAction::Delete(permanent)) {
            return;
        }
        let Some(p) = self.document.path.clone() else {
            return;
        };
        let result = if permanent {
            std::fs::remove_file(&p).map_err(Error::from)
        } else {
            trash::delete(&p).map_err(|e| Error::Other(e.to_string()))
        };
        match result {
            Ok(()) => {
                self.document.files.retain(|f| f != &p);
                self.document.image = None;
                self.document.texture = None;
                self.document.path = None;
                self.document.file_bytes = None;
                self.document.created = None;
                self.document.file_undo = None;
                if let Some(index) =
                    model::index_after_removal(self.document.index, self.document.files.len())
                {
                    self.document.index = index;
                    self.request_load(self.document.files[self.document.index].clone());
                }
            }
            Err(e) => self.fail(e),
        }
    }
    pub(crate) fn export_ai_webp(&mut self) {
        if self.background.busy {
            return;
        }
        let Some(pixels) = self.document.image.clone() else {
            return;
        };
        let Some(prompt) = ai_webp::prompt(&self.document.image_info) else {
            return;
        };
        let source = self.source_path();
        let stem = source.as_deref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy();
        let mut dialog = platform::file_dialog()
            .set_title(t("Save WebP with AI parameters (80%)"))
            .set_file_name(format!("{stem}-ai.webp"))
            .add_filter("WebP", &["webp"]);
        if let Some(parent) = source.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(parent);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        self.background.busy = true;
        self.background.saves.begin();
        self.background
            .jobs
            .spawn(move || Message::Export(ai_webp::export(&pixels, &path, &prompt, Format::Webp, 80, true)));
    }
    pub(crate) fn save_original(&mut self) {
        if self.document.image.is_none() || self.background.busy {
            return;
        }
        let format = match self
            .document
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("jpg" | "jpeg") => Format::Jpeg,
            Some("webp") => Format::Webp,
            Some("jxl") => Format::Jxl,
            _ => Format::Png,
        };
        let format = self.settings.save_format.unwrap_or(format);
        let source = self.document.path.clone().or_else(|| {
            self.document.book.as_ref().and_then(|book| book.pages.get(self.document.index).cloned())
        });
        let last_quality = if save_dialog::QUALITY_PRESETS.contains(&self.settings.save_quality) {
            self.settings.save_quality
        } else {
            save_dialog::DEFAULT_QUALITY
        };
        if let Some(result) = platform::native_save_dialog(source.as_deref(), format, last_quality) {
            match result {
                Ok(Some(choice)) => {
                    self.settings.remember_save(choice.format, choice.quality);
                    let quality = if choice.format == Format::Png {
                        100
                    } else {
                        choice.quality.unwrap_or(last_quality)
                    };
                    let pixels = self.document.image.clone().unwrap();
                    self.background.busy = true;
                    self.background.saves.begin();
                    self.background.jobs.spawn(move || {
                        let result = match source.as_deref().filter(|_| choice.preserve_metadata) {
                            Some(source) => {
                                save_metadata::save(&pixels, source, &choice.path, choice.format, quality)
                            }
                            None => backend::export(&pixels, &choice.path, choice.format, quality),
                        };
                        Message::Saved(choice.path, result)
                    });
                }
                Ok(None) => {}
                Err(error) => self.fail(error),
            }
            return;
        }
        self.feedback.dialog =
            Some(Dialog::SaveAs(SaveAs { format, quality: last_quality, preserve_metadata: false }));
    }
    pub(crate) fn export_dialog(&mut self, format: Format) {
        self.export_dialog_with_metadata(format, false, None);
    }
    pub(crate) fn export_dialog_with_metadata(
        &mut self,
        format: Format,
        preserve_metadata: bool,
        quality: Option<u8>,
    ) -> bool {
        let Some(p) = self.pick_export_path(format) else {
            return false;
        };
        // The native dialog already confirms replacement of this exact path.
        self.export_to(p, format, preserve_metadata, quality, None);
        true
    }
    /// Save dialog: asks for the file name and saves with every option of `encoding`.
    pub(crate) fn save_with_encoding(
        &mut self,
        format: Format,
        preserve_metadata: bool,
        encoding: Encoding,
    ) -> bool {
        let Some(p) = self.pick_export_path(format) else {
            return false;
        };
        self.export_to(p, format, preserve_metadata, Some(encoding.quality), Some(encoding));
        true
    }
    /// The destination chosen in a file dialog for an export in `format`.
    fn pick_export_path(&mut self, format: Format) -> Option<PathBuf> {
        if self.document.image.is_none() || self.background.busy {
            return None;
        }
        let stem =
            self.document.path.as_ref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy();
        let mut d = platform::file_dialog()
            .set_file_name(format!("{stem}-export.{}", format.ext()))
            .add_filter(format.name(), &[format.ext()]);
        if let Some(parent) = self.document.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(parent);
        }
        d.save_file()
    }
    fn export_to(
        &mut self,
        p: PathBuf,
        format: Format,
        preserve_metadata: bool,
        quality: Option<u8>,
        encoding: Option<Encoding>,
    ) {
        let Some(im) = self.document.image.clone() else {
            return;
        };
        self.background.busy = true;
        self.background.saves.begin();
        crate::app::settings::remember(&mut self.settings.recent_saved, &p);
        let q = quality.unwrap_or_else(|| self.settings.export_quality(format));
        let original = self.document.path.clone().or_else(|| {
            self.document.book.as_ref().and_then(|book| book.pages.get(self.document.index).cloned())
        });
        let source = original.clone().filter(|_| preserve_metadata);
        // The original's date, for Save with the original date.
        let date = original
            .filter(|_| encoding.is_some() && self.settings.keep_date)
            .and_then(|o| std::fs::metadata(o).and_then(|m| m.modified()).ok());
        self.background.jobs.spawn(move || {
            let mut result = match (source.as_deref(), encoding) {
                (Some(source), _) => save_metadata::save(&im, source, &p, format, q),
                (None, Some(encoding)) => backend::export_with(&im, &p, format, &encoding),
                (None, None) => backend::export(&im, &p, format, q),
            };
            if let (Ok(()), Some(date)) = (&result, date) {
                result = std::fs::File::options()
                    .write(true)
                    .open(&p)
                    .and_then(|file| file.set_modified(date))
                    .map_err(Error::from);
            }
            Message::Export(result)
        });
    }
    /// Runs `job` on a background thread, reporting progress per file.
    pub(crate) fn start_batch(&mut self, job: BatchJob) {
        if job.files.is_empty() {
            return;
        }
        self.background.busy = true;
        self.background.saves.begin();
        self.background.batch_progress = Some((0, job.files.len()));
        let reporter = self.background.jobs.sender();
        let cancel = Arc::new(AtomicBool::new(false));
        self.background.batch_cancel = Some(cancel.clone());
        self.background.jobs.spawn(move || {
            let mut errors = vec![];
            let total = job.files.len();
            for (n, p) in job.files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let r = batch_file(&job, n, p, &reporter);
                if let Err(e) = r {
                    errors.push((p.clone(), e));
                }
                reporter.send(Message::BatchProgress(n + 1, total));
            }
            Message::BatchDone(errors)
        });
    }
    pub(crate) fn clipboard_copy(&mut self) {
        if let Some(im) = &self.document.image {
            let shape = self.settings.selection_shape;
            let selected = self.edits.selection.map(|c| crate::selection::cut_out(im, c, shape));
            let im = selected.as_ref().unwrap_or(im);
            let r = (|| {
                if self.clipboard.is_none() {
                    self.clipboard = Some(arboard::Clipboard::new()?);
                }
                self.clipboard.as_mut().unwrap().set_image(arboard::ImageData {
                    width: im.width() as usize,
                    height: im.height() as usize,
                    bytes: std::borrow::Cow::Borrowed(im.as_raw()),
                })
            })();
            match r {
                Ok(()) => self.toast("Image copied."),
                Err(e) => self.fail(Error::Other(e.to_string())),
            }
        }
    }
    pub(crate) fn clipboard_paste(&mut self, ctx: &egui::Context) {
        if self.confirm_abandon(PendingAction::Paste) {
            return;
        }
        match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            Ok(im) => {
                if let Some(pixels) =
                    RgbaImage::from_raw(im.width as u32, im.height as u32, im.bytes.into_owned())
                {
                    self.document.path = None;
                    self.document.file_bytes = None;
                    self.document.created = None;
                    self.document.book = None;
                    self.document.files.clear();
                    self.document.jpeg = None;
                    self.document.file_undo = None;
                    self.loader.cancel();
                    self.document.loading = None;
                    self.document.image = Some(Arc::new(pixels));
                    self.edits.history.clear();
                    self.edits.redo.clear();
                    self.edits.selection = None;
                    self.edits.dirty = true;
                    self.view.pan = Vec2::ZERO;
                    self.document.index = 0;
                    self.edits.lossless = false;
                    self.view.align = true;
                    self.view.zoom_notice = None;
                    self.update_texture(ctx);
                }
            }
            Err(arboard::Error::ContentNotAvailable) => {
                self.fail(Error::Message("There is no image on the clipboard."));
            }
            Err(_) => self.fail(Error::Message("Could not access the clipboard.")),
        }
    }
    pub(crate) fn print_image(&mut self) {
        let Some(pixels) = self.document.image.clone() else {
            return;
        };
        let title = self
            .document
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "LumeView".into());
        let reporter = self.background.jobs.sender();
        platform::print(pixels, title, move |result| reporter.send(Message::Printed(result)));
    }
    pub(crate) fn show_information(&mut self) {
        let Some(pixels) = self.document.image.clone() else {
            return;
        };
        let path =
            self.document.path.clone().or_else(|| {
                self.document.book.as_ref().and_then(|b| b.pages.get(self.document.index).cloned())
            });
        self.background.busy = true;
        self.background
            .jobs
            .spawn(move || Message::Information(image_details::information(path.as_deref(), &pixels)));
    }
    pub(crate) fn panorama_dialog(&mut self) {
        if self.confirm_abandon(PendingAction::Panorama) {
            return;
        }
        self.feedback.dialog = Some(Dialog::Panorama(Panorama {
            files: Vec::new(),
            vertical: false,
            gap: "0".into(),
            color: [0, 0, 0],
        }));
    }
}

/// One run of the batch dialog: what to do with each of `files`.
pub(crate) struct BatchJob {
    pub(crate) files: Vec<PathBuf>,
    /// Output folder.
    pub(crate) dest: PathBuf,
    pub(crate) format: Format,
    pub(crate) quality: u8,
    pub(crate) resize: Option<batch::Resize>,
    pub(crate) naming: Option<batch::Naming>,
    pub(crate) convert: bool,
    pub(crate) preserve_ai: bool,
}

/// Renames, or converts and resizes, the `n`th file `p` of `job`.
fn batch_file(job: &BatchJob, n: usize, p: &Path, reporter: &Reporter<Message>) -> Result<(), Error> {
    let &BatchJob { ref dest, format, quality, resize, ref naming, convert, preserve_ai, .. } = job;
    if !convert && resize.is_none() {
        let naming = naming.as_ref().ok_or(Error::Message("Invalid name or numbering."))?;
        let extension = p.extension().unwrap_or_default().to_string_lossy();
        let name = naming.filename(n, &extension)?;
        let new = batch::rename_file(p, &name)?;
        reporter.send(Message::BatchRenamed(p.to_path_buf(), new));
        return Ok(());
    }
    let source_extension = p.extension().unwrap_or_default().to_string_lossy();
    let extension = if convert { format.ext() } else { source_extension.as_ref() };
    let filename = if let Some(naming) = naming {
        naming.filename(n, extension)?
    } else {
        format!("{}.{}", p.file_stem().unwrap_or_default().to_string_lossy(), extension)
    };
    let target = batch_target(dest, &filename, extension, naming.is_some(), Path::exists)?;
    let im = backend::load(p)?;
    let resized = resize.map(|r| batch::resized(&im.pixels, r)).transpose()?;
    if convert {
        batch::export_converted(
            resized.as_ref().unwrap_or(&im.pixels),
            p,
            &target,
            format,
            quality,
            preserve_ai,
        )
    } else {
        batch::export_resized_original(resized.as_ref().unwrap_or(&im.pixels), p, &target, quality)
    }
}

/// The output path for `filename` in `dest` that `exists` reports free. A taken numbered name
/// (`numbered`) is an error; any other taken name gets `-1`, `-2`, … appended to its stem, with
/// `extension`.
fn batch_target(
    dest: &Path,
    filename: &str,
    extension: &str,
    numbered: bool,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, Error> {
    let mut target = dest.join(filename);
    let mut count = 1;
    while exists(&target) {
        if numbered {
            return Err(Error::Message("The destination already exists. No file was replaced."));
        }
        let stem = Path::new(filename).file_stem().unwrap_or_default().to_string_lossy();
        target = dest.join(format!("{stem}-{count}.{extension}"));
        count += 1;
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken<'a>(names: &'a [&'a str]) -> impl Fn(&Path) -> bool + 'a {
        move |p| names.iter().any(|n| p == Path::new("out").join(n))
    }

    #[test]
    fn free_batch_name_is_used_as_is() {
        let target = batch_target(Path::new("out"), "photo.webp", "webp", false, taken(&[])).unwrap();
        assert_eq!(target, Path::new("out").join("photo.webp"));
        let target = batch_target(Path::new("out"), "img_001.png", "png", true, taken(&["img_002.png"]));
        assert_eq!(target.unwrap(), Path::new("out").join("img_001.png"));
    }

    #[test]
    fn taken_batch_name_gets_the_first_free_counter() {
        let names = ["photo.webp", "photo-1.webp", "photo-2.webp"];
        let target = batch_target(Path::new("out"), "photo.webp", "webp", false, taken(&names)).unwrap();
        assert_eq!(target, Path::new("out").join("photo-3.webp"));
        let target =
            batch_target(Path::new("out"), "archive.tar.gz", "gz", false, taken(&["archive.tar.gz"]))
                .unwrap();
        assert_eq!(target, Path::new("out").join("archive.tar-1.gz"));
    }

    #[test]
    fn taken_numbered_batch_name_is_never_replaced() {
        let target = batch_target(Path::new("out"), "img_001.png", "png", true, taken(&["img_001.png"]));
        assert!(target.is_err());
    }
}
