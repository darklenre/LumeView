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
        Arc, Mutex,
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
        self.save_with_options_dialog(format, last_quality);
    }
    /// Opens the in-app Save dialog, with every format option and the save profiles.
    pub(crate) fn save_with_options_dialog(&mut self, format: Format, quality: u8) {
        if self.document.image.is_none() || self.background.busy {
            return;
        }
        let original = self.document.path.clone();
        self.feedback.dialog = Some(Dialog::SaveAs(SaveAs::new(format, quality, original.as_deref())));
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
    /// Runs `job` in the background on `job.threads` workers, reporting progress per file.
    pub(crate) fn start_batch(&mut self, job: BatchJob) {
        if job.files.is_empty() {
            return;
        }
        self.background.busy = true;
        self.background.saves.begin();
        self.background.batch_progress = Some((0, job.files.len()));
        let reporter = self.background.jobs.sender();
        let cancel = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        self.background.batch_cancel = Some(cancel.clone());
        self.background.batch_pause = Some(paused.clone());
        self.background.jobs.spawn(move || {
            let total = job.files.len();
            let next = std::sync::atomic::AtomicUsize::new(0);
            let done = std::sync::atomic::AtomicUsize::new(0);
            let errors = Mutex::new(Vec::new());
            let log = Mutex::new(Vec::new());
            let questions = Questions { remembered: Mutex::new(None), reporter: &reporter, cancel: &cancel };
            // Renaming in place keeps the order of the numbers, so it runs on one worker.
            let workers = if job.renames_only() { 1 } else { job.threads.clamp(1, 16) };
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| loop {
                        while paused.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let n = next.fetch_add(1, Ordering::Relaxed);
                        let Some(p) = job.files.get(n) else {
                            break;
                        };
                        let line = match batch_file(&job, n, p, &reporter, &questions) {
                            Ok(written) if written.is_empty() => format!("{}: skipped", p.display()),
                            Ok(written) => written
                                .iter()
                                .map(|w| format!("{} -> {}", p.display(), w.display()))
                                .collect::<Vec<_>>()
                                .join("\n"),
                            Err(e) => {
                                let line = format!("{}: error: {}", p.display(), e.user_message());
                                errors.lock().unwrap_or_else(|e| e.into_inner()).push((p.clone(), e));
                                line
                            }
                        };
                        log.lock().unwrap_or_else(|e| e.into_inner()).push((n, line));
                        let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                        reporter.send(Message::BatchProgress(finished, total));
                    });
                }
            });
            let mut errors = errors.into_inner().unwrap_or_else(|e| e.into_inner());
            if job.log {
                let mut lines = log.into_inner().unwrap_or_else(|e| e.into_inner());
                lines.sort_by_key(|(n, _)| *n);
                let text: String = lines.into_iter().map(|(_, line)| line + "\n").collect();
                let folder = job.dest.clone().or_else(|| batch::common_folder(&job.files));
                if let Some(folder) = folder {
                    let name = format!("lumeview-batch-{}.log", chrono::Local::now().format("%Y%m%d-%H%M%S"));
                    if let Err(e) = write_log(&folder.join(&name), &text) {
                        errors.push((folder.join(name), e));
                    }
                }
            }
            Message::BatchDone(errors)
        });
    }
    /// The question of a running batch about an existing file, as a small window over the
    /// image; the answer resumes the batch.
    pub(crate) fn batch_question(&mut self, ctx: &egui::Context) {
        let Some((path, _)) = &self.background.batch_question else {
            return;
        };
        let mut answer = None;
        egui::Window::new(t("The file already exists"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(path.display().to_string());
                ui.label(t("Replace it?"));
                ui.horizontal(|ui| {
                    for (label, choice) in [
                        ("Yes", batch::Answer::Yes),
                        ("Yes to all", batch::Answer::YesToAll),
                        ("No", batch::Answer::No),
                        ("No to all", batch::Answer::NoToAll),
                        ("Cancel", batch::Answer::Cancel),
                    ] {
                        if ui.button(t(label)).clicked() {
                            answer = Some(choice);
                        }
                    }
                });
            });
        if let Some(answer) = answer {
            if let Some((_, reply)) = self.background.batch_question.take() {
                let _ = reply.send(answer);
            }
        }
    }
    pub(crate) fn clipboard_copy(&mut self) {
        if let Some(im) = &self.document.image {
            let selected = self.edits.selection.map(|c| crate::selection::cut_out(im, &self.shaped(c)));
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
    /// Opens the Print dialog, where the page layout is chosen before printing.
    pub(crate) fn print_image(&mut self) {
        if self.document.image.is_some() && !self.background.busy {
            self.feedback.dialog = Some(Dialog::PrintSetup(Default::default()));
        }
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
    /// Output folder; `None` writes beside each source file.
    pub(crate) dest: Option<PathBuf>,
    /// With an output folder, the source folder whose subfolders are recreated in it.
    pub(crate) mirror: Option<PathBuf>,
    pub(crate) format: Format,
    pub(crate) encoding: Encoding,
    pub(crate) resize: Option<batch::Resize>,
    /// Let a resize make an image larger.
    pub(crate) enlarge: bool,
    pub(crate) naming: Option<batch::Naming>,
    pub(crate) convert: bool,
    pub(crate) preserve_ai: bool,
    /// Image edits applied in order after the resize.
    pub(crate) edits: Vec<batch::Edit>,
    /// What to do when an output file already exists.
    pub(crate) existing: batch::Existing,
    /// Write every page of multipage files, each to its own file.
    pub(crate) all_pages: bool,
    /// Move each original to the recycle bin once its output is written.
    pub(crate) delete_originals: bool,
    /// Give each output file the modification date of its source.
    pub(crate) keep_date: bool,
    /// Write a log of every file to the output folder.
    pub(crate) log: bool,
    pub(crate) threads: usize,
}

impl BatchJob {
    /// Whether the job only renames files in place.
    fn renames_only(&self) -> bool {
        !self.convert && self.resize.is_none() && self.edits.is_empty()
    }
}

/// The answers about existing files shared by the workers of a batch: one question at a time,
/// and an answer for every later file once given.
struct Questions<'a> {
    remembered: Mutex<Option<bool>>,
    reporter: &'a Reporter<Message>,
    cancel: &'a AtomicBool,
}

impl Questions<'_> {
    /// Whether to replace `target`, asking unless an earlier answer covers every file. Cancel
    /// stops the batch.
    fn replace(&self, target: &Path) -> bool {
        let mut remembered = self.remembered.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(all) = *remembered {
            return all;
        }
        let (answer, question) = std::sync::mpsc::channel();
        self.reporter.send(Message::BatchAsk(target.to_path_buf(), answer));
        match question.recv().unwrap_or(batch::Answer::Cancel) {
            batch::Answer::Yes => true,
            batch::Answer::No => false,
            batch::Answer::YesToAll => {
                *remembered = Some(true);
                true
            }
            batch::Answer::NoToAll => {
                *remembered = Some(false);
                false
            }
            batch::Answer::Cancel => {
                self.cancel.store(true, Ordering::Relaxed);
                *remembered = Some(false);
                false
            }
        }
    }
}

/// Writes the batch log `text` to the new file `path`.
fn write_log(path: &Path, text: &str) -> Result<(), Error> {
    use std::io::Write;
    let staged = crate::publish::stage_in(path.parent().unwrap_or(Path::new(".")), ".log")?;
    staged.as_file().write_all(text.as_bytes())?;
    crate::publish::publish(staged, path, crate::publish::Collision::Refuse)
}

/// Where `filename` is written in `dir`, and whether it replaces a file there; `None` when an
/// existing file is kept and nothing is written.
fn batch_destination(
    job: &BatchJob,
    dir: &Path,
    filename: &str,
    extension: &str,
    questions: &Questions,
) -> Result<Option<(PathBuf, bool)>, Error> {
    let wanted = dir.join(filename);
    if !wanted.exists() {
        return Ok(Some((wanted, false)));
    }
    match job.existing {
        batch::Existing::Replace => Ok(Some((wanted, true))),
        batch::Existing::Ask => Ok(questions.replace(&wanted).then_some((wanted, true))),
        batch::Existing::Number => batch_target(dir, filename, extension, job.naming.is_some(), Path::exists)
            .map(|t| Some((t, false))),
    }
}

/// Renames, or converts, resizes and edits, the `n`th file `p` of `job`; returns the files
/// written, none when existing files were kept.
fn batch_file(
    job: &BatchJob,
    n: usize,
    p: &Path,
    reporter: &Reporter<Message>,
    questions: &Questions,
) -> Result<Vec<PathBuf>, Error> {
    if job.renames_only() {
        let naming = job.naming.as_ref().ok_or(Error::Message("Invalid name or numbering."))?;
        let extension = p.extension().unwrap_or_default().to_string_lossy();
        let name = naming.filename(n, p, &extension)?;
        let new = batch::rename_file(p, &name)?;
        reporter.send(Message::BatchRenamed(p.to_path_buf(), new.clone()));
        return Ok(vec![new]);
    }
    let source_extension = p.extension().unwrap_or_default().to_string_lossy();
    let extension = if job.convert { job.format.ext() } else { source_extension.as_ref() };
    let filename = match &job.naming {
        Some(naming) => naming.filename(n, p, extension)?,
        None => format!("{}.{}", p.file_stem().unwrap_or_default().to_string_lossy(), extension),
    };
    let dir = match &job.dest {
        Some(dest) => batch::output_folder(dest, job.mirror.as_deref(), p),
        None => p.parent().unwrap_or(Path::new(".")).to_path_buf(),
    };
    if job.mirror.is_some() {
        std::fs::create_dir_all(&dir)?;
    }
    let pages =
        if job.all_pages && crate::pages::multipage(p) { crate::pages::count(p).unwrap_or(1) } else { 1 };
    let mut written = Vec::new();
    for page in 0..pages {
        let name = if pages > 1 { batch::page_filename(&filename, page, pages) } else { filename.clone() };
        let Some((target, replace)) = batch_destination(job, &dir, &name, extension, questions)? else {
            continue;
        };
        let im = if pages > 1 { backend::load_magick_page(p, None, page)? } else { backend::load(p)? };
        let mut pixels = match job.resize {
            Some(resize) => batch::resized(&im.pixels, resize, job.enlarge)?,
            None => (*im.pixels).clone(),
        };
        for edit in &job.edits {
            pixels = edit(&pixels, p);
        }
        if job.convert {
            batch::export_converted(
                &pixels,
                p,
                &target,
                job.format,
                &job.encoding,
                job.preserve_ai,
                replace,
            )?;
        } else {
            batch::export_resized_original(&pixels, p, &target, job.encoding.quality, replace)?;
        }
        if job.keep_date {
            if let Ok(date) = std::fs::metadata(p).and_then(|m| m.modified()) {
                std::fs::File::options().write(true).open(&target)?.set_modified(date)?;
            }
        }
        written.push(target);
    }
    if job.delete_originals && !written.is_empty() && !written.iter().any(|w| w == p) {
        trash::delete(p).map_err(|e| Error::Other(e.to_string()))?;
    }
    Ok(written)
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

    fn job(files: Vec<PathBuf>, dest: &Path, existing: batch::Existing) -> BatchJob {
        BatchJob {
            mirror: batch::common_folder(&files),
            files,
            dest: Some(dest.to_path_buf()),
            format: Format::Png,
            encoding: Encoding::default(),
            resize: None,
            enlarge: false,
            naming: None,
            convert: true,
            preserve_ai: false,
            edits: Vec::new(),
            existing,
            all_pages: false,
            delete_originals: false,
            keep_date: false,
            log: false,
            threads: 1,
        }
    }

    /// Needs ImageMagick for the PNG output.
    #[test]
    #[ignore]
    fn batch_mirrors_folders_and_handles_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let (source, out) = (dir.path().join("in"), dir.path().join("out"));
        std::fs::create_dir_all(source.join("sub")).unwrap();
        let files = vec![source.join("a.png"), source.join("sub/b.png")];
        for (n, file) in files.iter().enumerate() {
            RgbaImage::from_pixel(4, 4, image::Rgba([n as u8 * 100, 0, 0, 255])).save(file).unwrap();
        }
        let jobs = crate::jobs::Jobs::new(egui::Context::default());
        let reporter = jobs.sender();
        let cancel = AtomicBool::new(false);
        let questions = Questions { remembered: Mutex::new(None), reporter: &reporter, cancel: &cancel };
        let run =
            |job: &BatchJob, n: usize| batch_file(job, n, &job.files[n], &reporter, &questions).unwrap();
        let numbered = job(files.clone(), &out, batch::Existing::Number);
        assert_eq!(run(&numbered, 1), [out.join("sub/b.png")]);
        assert_eq!(run(&numbered, 1), [out.join("sub/b-1.png")]);
        let replacing = job(files.clone(), &out, batch::Existing::Replace);
        assert_eq!(run(&replacing, 0), [out.join("a.png")]);
        assert_eq!(run(&replacing, 0), [out.join("a.png")]);
        // An answer for every file is remembered, so no question is asked.
        *questions.remembered.lock().unwrap() = Some(false);
        assert!(run(&job(files, &out, batch::Existing::Ask), 0).is_empty());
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
