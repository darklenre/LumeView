//! File operations: save, export, batch, rename, move, delete, clipboard, print, information and panorama.

use crate::{
    ai_webp,
    app::{
        dialogs::{Delete, Dialog, Panorama, PendingAction, SaveAs},
        messages::Message,
        App,
    },
    backend::{self, Error, Format},
    batch,
    i18n::t,
    image_details, model, platform, save_dialog, save_metadata,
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
            self.fail(Error::Message("Já existe um arquivo com esse nome. Nenhum arquivo foi substituído."));
            return;
        }
        match std::fs::rename(&p, &dest) {
            Ok(()) => {
                if let Some(u) = &mut self.document.file_undo {
                    if u.path == p {
                        u.path = dest.clone();
                    }
                }
                self.document.files = model::folder_files(&dest);
                self.document.index = self.document.files.iter().position(|f| f == &dest).unwrap_or(0);
                self.document.path = Some(dest);
                self.toast("Arquivo renomeado. O conteúdo e o formato não foram convertidos.");
            }
            Err(e) => self.fail(e),
        }
    }
    pub(crate) fn move_file(&mut self, copy: bool) {
        let Some(p) = self.document.path.clone() else {
            return;
        };
        if let Some(dir) = platform::file_dialog()
            .set_title(if copy { "Copiar para pasta" } else { "Mover para pasta" })
            .pick_folder()
        {
            let dest = dir.join(p.file_name().unwrap_or_default());
            if dest.exists() {
                self.fail(Error::Message("O destino já existe. Nenhum arquivo foi substituído."));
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
                    self.toast(if copy { "Arquivo copiado." } else { "Arquivo movido." });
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
                if !self.document.files.is_empty() {
                    self.document.index = self.document.index.min(self.document.files.len() - 1);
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
            .set_title(t("Salvar WebP com parâmetros de IA (80%)"))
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
        if self.document.image.is_none() || self.background.busy {
            return false;
        }
        let stem =
            self.document.path.as_ref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy();
        let mut d = platform::file_dialog()
            .set_file_name(format!("{stem}-export.{}", format.ext()))
            .add_filter(format.coder(), &[format.ext()]);
        if let Some(p) = &self.document.path {
            if let Some(parent) = p.parent() {
                d = d.set_directory(parent);
            }
        }
        let Some(p) = d.save_file() else {
            return false;
        };
        // The native dialog already confirms replacement of this exact path.
        self.export_to(p, format, preserve_metadata, quality);
        true
    }
    fn export_to(&mut self, p: PathBuf, format: Format, preserve_metadata: bool, quality: Option<u8>) {
        let Some(im) = self.document.image.clone() else {
            return;
        };
        self.background.busy = true;
        self.background.saves.begin();
        let q = quality.unwrap_or_else(|| self.settings.export_quality(format));
        let source = preserve_metadata
            .then(|| {
                self.document.path.clone().or_else(|| {
                    self.document.book.as_ref().and_then(|book| book.pages.get(self.document.index).cloned())
                })
            })
            .flatten();
        self.background.jobs.spawn(move || {
            let result = match source.as_deref() {
                Some(source) => save_metadata::save(&im, source, &p, format, q),
                None => backend::export(&im, &p, format, q),
            };
            Message::Export(result)
        });
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_batch(
        &mut self,
        files: Vec<PathBuf>,
        dest: PathBuf,
        format: Format,
        quality: u8,
        resize: Option<batch::Resize>,
        naming: Option<batch::Naming>,
        convert: bool,
        preserve_ai: bool,
    ) {
        if files.is_empty() {
            return;
        }
        self.background.busy = true;
        self.background.saves.begin();
        self.background.batch_progress = Some((0, files.len()));
        let reporter = self.background.jobs.sender();
        let cancel = Arc::new(AtomicBool::new(false));
        self.background.batch_cancel = Some(cancel.clone());
        self.background.jobs.spawn(move || {
            let mut errors = vec![];
            let total = files.len();
            for (n, p) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let r = (|| {
                    if !convert && resize.is_none() {
                        let naming = naming.as_ref().ok_or(Error::Message("Nome ou numeração inválidos."))?;
                        let extension = p.extension().unwrap_or_default().to_string_lossy();
                        let name = naming.filename(n, &extension)?;
                        let new = batch::rename_file(p, &name)?;
                        reporter.send(Message::BatchRenamed(p.clone(), new));
                        return Ok(());
                    }
                    let source_extension = p.extension().unwrap_or_default().to_string_lossy();
                    let extension = if convert { format.ext() } else { source_extension.as_ref() };
                    let filename = if let Some(naming) = &naming {
                        naming.filename(n, extension)?
                    } else {
                        format!("{}.{}", p.file_stem().unwrap_or_default().to_string_lossy(), extension)
                    };
                    let mut target = dest.join(&filename);
                    let mut count = 1;
                    while target.exists() {
                        if naming.is_some() {
                            return Err(Error::Message(
                                "O destino já existe. Nenhum arquivo foi substituído.",
                            ));
                        }
                        let stem = Path::new(&filename).file_stem().unwrap_or_default().to_string_lossy();
                        target = dest.join(format!("{stem}-{count}.{extension}"));
                        count += 1;
                    }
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
                        batch::export_resized_original(
                            resized.as_ref().unwrap_or(&im.pixels),
                            p,
                            &target,
                            quality,
                        )
                    }
                })();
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
            let selected =
                self.edits.selection.map(|c| image::imageops::crop_imm(&**im, c.x, c.y, c.w, c.h).to_image());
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
                Ok(()) => self.toast("Imagem copiada."),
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
                self.fail(Error::Message("Não há uma imagem na área de transferência."));
            }
            Err(_) => self.fail(Error::Message("Não foi possível acessar a área de transferência.")),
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
