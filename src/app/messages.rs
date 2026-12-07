//! Results that background jobs send back to the UI thread, and their handlers.

use super::dialogs::Dialog;
use super::App;
use crate::{
    animation,
    backend::Loaded,
    comic,
    error::{self, Error},
    i18n::t,
    model, platform,
};
use eframe::egui::{self, Vec2};
use image::RgbaImage;
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    time::Instant,
};

/// A finished background job, delivered to the UI thread.
pub(crate) enum Message {
    Painted(Arc<RgbaImage>, error::Result<RgbaImage>),
    Animation(u64, error::Result<animation::Animation>),
    Panorama(error::Result<RgbaImage>),
    Book(error::Result<Arc<comic::Book>>),
    Export(error::Result<()>),
    /// Printing reached its end or its last UI-thread step.
    Printed(error::Result<platform::PrintProgress>),
    Saved(PathBuf, error::Result<()>),
    Information(error::Result<Vec<(String, String)>>),
    Lossless(error::Result<PathBuf>),
    Restore(error::Result<(PathBuf, Loaded)>),
    BatchProgress(usize, usize),
    /// The batch ended; each file that failed, with its error.
    BatchDone(Vec<(PathBuf, Error)>),
    /// A batch asks whether to replace an existing file; the answer goes back on the channel.
    BatchAsk(PathBuf, std::sync::mpsc::Sender<crate::batch::Answer>),
    BatchRenamed(PathBuf, PathBuf),
    /// The page count of a multipage document.
    Pages(PathBuf, error::Result<usize>),
    /// A page of the open multipage document, decoded.
    Page(PathBuf, usize, error::Result<Loaded>),
    /// JPEG files were rewritten or copied.
    JpegWritten(error::Result<Vec<PathBuf>>),
    /// A screenshot: where it was saved, if anywhere, and its pixels; the flag restores the window.
    Captured(bool, error::Result<(Option<PathBuf>, Loaded)>),
    /// The text recognized in the image.
    Recognized(error::Result<String>),
    /// A thumbnail of page `n` of a document, for the Edit pages dialog.
    PageThumbnail(PathBuf, usize, Option<std::sync::Arc<RgbaImage>>),
    /// The JPEG size of the image at a quality and grayscale setting, for the Save dialog.
    SizeEstimate((u8, bool), u64),
    /// The document written by the Edit pages dialog.
    PagesSaved(PathBuf, error::Result<()>),
    /// A new image appeared in the watched folder.
    Watched(PathBuf),
    /// Watching the folder stopped.
    WatchEnded,
}

impl App {
    /// Applies finished loads and every pending background result.
    pub(super) fn handle_messages(&mut self, ctx: &egui::Context) {
        self.poll_loader(ctx);
        let pending: Vec<Message> = self.background.jobs.drain().collect();
        for m in pending {
            let save_result = match &m {
                Message::Saved(_, result) | Message::Export(result) => Some(result.is_ok()),
                Message::Lossless(result) => Some(result.is_ok()),
                Message::PagesSaved(_, result) => Some(result.is_ok()),
                Message::JpegWritten(result) => Some(result.is_ok()),
                Message::Restore(result) => Some(result.is_ok()),
                Message::BatchDone(errors) => Some(errors.is_empty()),
                _ => None,
            };
            let close_after_save = save_result.is_some_and(|success| self.background.saves.finish(success));
            if !self.background.saves.active() && matches!(self.feedback.dialog, Some(Dialog::Saving { .. }))
            {
                self.feedback.dialog = None;
            }
            self.dispatch(ctx, m);
            if self.background.saves.active() {
                self.background.busy = true;
            }
            if close_after_save {
                self.close_program(ctx);
            }
        }
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        while let Ok(ready) = self.loader.ready.try_recv() {
            if self.document.loading.as_ref().map(|(id, _)| *id) != Some(ready.id) {
                continue;
            }
            self.document.loading = None;
            match ready.result {
                Ok(im) => self.install_prepared(ctx, ready.path, im),
                Err(e) => self.fail(e),
            }
        }
    }

    fn dispatch(&mut self, ctx: &egui::Context, m: Message) {
        match m {
            Message::Animation(generation, result) => self.on_animation(generation, result),
            Message::Information(result) => self.on_information(result),
            Message::Book(r) => self.on_book(r),
            Message::Restore(r) => self.on_restore(ctx, r),
            Message::Painted(source, result) => self.on_painted(ctx, source, result),
            Message::Panorama(result) => self.on_panorama(ctx, result),
            Message::Lossless(r) => self.on_lossless(r),
            Message::Saved(path, result) => self.on_saved(path, result),
            Message::Export(r) => self.on_exported(r),
            Message::BatchRenamed(old, new) => self.on_batch_renamed(old, new),
            Message::BatchProgress(n, total) => self.background.batch_progress = Some((n, total)),
            Message::BatchDone(errors) => self.on_batch_done(errors),
            Message::BatchAsk(path, answer) => self.background.batch_question = Some((path, answer)),
            Message::Printed(result) => self.on_printed(result),
            Message::Watched(path) => self.on_watched(path),
            Message::JpegWritten(result) => self.on_jpeg_written(result),
            Message::Captured(restore, result) => self.on_captured(ctx, restore, result),
            Message::Recognized(result) => self.on_recognized(result),
            Message::PageThumbnail(path, page, pixels) => self.on_page_thumbnail(path, page, pixels),
            Message::PagesSaved(path, result) => self.on_pages_saved(path, result),
            Message::SizeEstimate(key, bytes) => {
                if let Some(Dialog::SaveAs(state)) = &mut self.feedback.dialog {
                    state.estimate = Some((key, bytes));
                    state.estimating = None;
                }
            }
            Message::Pages(path, Ok(pages)) => {
                if self.document.path.as_ref() == Some(&path) {
                    self.document.pages = pages;
                }
            }
            Message::Pages(_, Err(_)) => {}
            Message::Page(path, page, result) => self.on_page(ctx, path, page, result),
            Message::WatchEnded => {}
        }
    }

    fn on_animation(&mut self, generation: u64, result: error::Result<animation::Animation>) {
        if generation == self.animation.generation && self.document.path.is_some() {
            match result {
                Ok(animation) if animation.frames.len() > 1 => {
                    self.animation.index = 0;
                    self.animation.loops = 0;
                    self.animation.paused = false;
                    self.animation.deadline = Instant::now() + animation.frames[0].1;
                    self.animation.textures = vec![None; animation.frames.len()];
                    self.animation.current = Some(animation);
                }
                Ok(_) => {}
                Err(e) => self.fail(e),
            }
        }
    }

    fn on_information(&mut self, result: error::Result<Vec<(String, String)>>) {
        self.background.busy = false;
        match result {
            Ok(rows) => {
                self.document.image_info = rows;
                self.feedback.dialog = Some(Dialog::Information);
            }
            Err(e) => self.fail(e),
        }
    }

    fn on_book(&mut self, r: error::Result<Arc<comic::Book>>) {
        self.background.busy = false;
        match r {
            Ok(b) => {
                self.document.files = b.pages.clone();
                self.document.index = 0;
                self.document.book = Some(b);
                self.request_load(self.document.files[0].clone());
            }
            Err(e) => self.fail(e),
        }
    }

    fn on_restore(&mut self, ctx: &egui::Context, r: error::Result<(PathBuf, Loaded)>) {
        self.background.busy = false;
        match r {
            Ok((p, im)) => {
                self.install(ctx, p, im);
                self.toast("Original file restored.");
            }
            Err(e) => self.fail(e),
        }
    }

    fn on_painted(&mut self, ctx: &egui::Context, source: Arc<RgbaImage>, result: error::Result<RgbaImage>) {
        self.background.busy = false;
        let reselect = self.edits.reselect.take();
        if self.document.image.as_ref().is_some_and(|current| Arc::ptr_eq(current, &source)) {
            match result {
                Ok(pixels) => {
                    self.commit_paint(ctx, pixels);
                    self.edits.selection = reselect;
                }
                Err(error) => self.fail(error),
            }
        }
    }

    fn on_lossless(&mut self, r: error::Result<PathBuf>) {
        self.background.busy = false;
        match r {
            Ok(saved) => {
                self.edits.selection = None;
                self.edits.lossless = false;
                if let Some(source) = self.document.path.clone() {
                    self.document.files = model::folder_files(&source, self.settings.sort);
                    self.document.index = self.document.files.iter().position(|p| p == &source).unwrap_or(0);
                }
                self.toast(format!(
                    "Image saved: {}",
                    saved.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
            Err(e) => self.fail(e),
        }
    }

    fn on_saved(&mut self, path: PathBuf, result: error::Result<()>) {
        if result.is_ok() {
            crate::app::settings::remember(&mut self.settings.recent_saved, &path);
        }
        self.background.busy = false;
        match result {
            Ok(()) => {
                self.toast("Image saved.");
                self.edits.dirty = false;
                self.open(path);
            }
            Err(e) => self.fail(e),
        }
    }

    fn on_exported(&mut self, r: error::Result<()>) {
        self.background.busy = false;
        match r {
            Ok(()) => self.toast("Image exported."),
            Err(e) => self.fail(e),
        }
    }

    fn on_batch_renamed(&mut self, old: PathBuf, new: PathBuf) {
        for path in &mut self.document.files {
            if *path == old {
                *path = new.clone();
            }
        }
        if self.document.path.as_ref() == Some(&old) {
            self.document.path = Some(new.clone());
        }
        if let Some(undo) = &mut self.document.file_undo {
            if undo.path == old {
                undo.path = new;
            }
        }
        self.loader.invalidate();
    }

    fn on_batch_done(&mut self, errors: Vec<(PathBuf, Error)>) {
        self.background.busy = false;
        self.background.batch_progress = None;
        self.background.batch_pause = None;
        self.background.batch_question = None;
        let cancelled =
            self.background.batch_cancel.take().map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
        if errors.is_empty() {
            self.toast(if cancelled {
                "Batch canceled. Completed files were kept."
            } else {
                "Batch completed."
            });
        } else {
            self.fail(Error::Other(batch_failures(&errors)));
        }
    }

    fn on_panorama(&mut self, ctx: &egui::Context, result: error::Result<RgbaImage>) {
        self.background.busy = false;
        match result {
            Ok(pixels) => self.install_panorama(ctx, pixels),
            Err(e) => self.fail(e),
        }
    }

    fn install_panorama(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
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

    fn on_printed(&mut self, result: error::Result<platform::PrintProgress>) {
        let result = match result {
            Ok(platform::PrintProgress::Finished { confirm }) => Ok(confirm),
            Ok(platform::PrintProgress::FinishOnUiThread(step)) => step(),
            Err(e) => Err(e),
        };
        match result {
            Ok(true) => self.toast(t("Image sent to the printer.")),
            Ok(false) => {}
            Err(e) => self.fail(e),
        }
    }
}

/// The error dialog text for the files a batch could not process: a header and one line per
/// file, its path and its error, all in the interface language.
fn batch_failures(errors: &[(PathBuf, Error)]) -> String {
    let lines: Vec<String> =
        errors.iter().map(|(path, error)| format!("{}: {}", path.display(), error.user_message())).collect();
    format!("{}\n{}", t("Batch failures:"), lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_language, Language};

    #[test]
    fn batch_failures_are_shown_in_the_interface_language() {
        let errors = vec![
            (PathBuf::from("fotos/a.png"), Error::Message("Invalid name or numbering.")),
            (PathBuf::from("fotos/b.jpg"), Error::Other("disco cheio".into())),
        ];
        set_language(Language::Portuguese);
        assert_eq!(
            batch_failures(&errors),
            "Falhas no lote:\nfotos/a.png: Nome ou numeração inválidos.\nfotos/b.jpg: disco cheio"
        );
        set_language(Language::Italian);
        assert_eq!(
            batch_failures(&errors),
            "Errori dell'elaborazione in blocco:\nfotos/a.png: Nome o numerazione non validi.\nfotos/b.jpg: disco cheio"
        );
        set_language(Language::Portuguese);
    }
}
