//! Multipage documents: moving between pages, extracting them, and building TIFF or PDF
//! documents from images.

use crate::{
    app::{
        dialogs::{Dialog, PageEditor},
        messages::Message,
        App,
    },
    backend::{self, Format, Loaded},
    error,
    i18n::t,
    pages, platform,
};
use eframe::egui;
use image::RgbaImage;
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
};

impl App {
    /// Whether the open file has more than one page.
    pub(crate) fn multipage(&self) -> bool {
        self.document.pages > 1 && self.document.path.is_some() && self.document.book.is_none()
    }
    /// Shows page `page` (from 0) of the open document.
    pub(crate) fn show_page(&mut self, page: usize) {
        if !self.multipage()
            || page >= self.document.pages
            || page == self.document.page
            || self.background.busy
        {
            return;
        }
        if self.confirm_abandon(crate::app::dialogs::PendingAction::Page(page)) {
            return;
        }
        let Some(path) = self.document.path.clone() else {
            return;
        };
        self.background.busy = true;
        self.background.jobs.spawn(move || {
            let result = backend::load_magick_page(&path, None, page);
            Message::Page(path, page, result)
        });
    }
    /// Moves `delta` pages; returns false when the document has a single page.
    pub(crate) fn step_page(&mut self, delta: isize) -> bool {
        if !self.multipage() {
            return false;
        }
        let page = (self.document.page as isize + delta).clamp(0, self.document.pages as isize - 1) as usize;
        self.show_page(page);
        true
    }
    pub(crate) fn on_page(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        page: usize,
        result: error::Result<Loaded>,
    ) {
        self.background.busy = false;
        if self.document.path.as_ref() != Some(&path) {
            return;
        }
        match result {
            Ok(loaded) => {
                self.animation.stop();
                self.document.page = page;
                self.document.jpeg = None;
                self.document.image = Some(loaded.pixels);
                self.edits.history.clear();
                self.edits.redo.clear();
                self.edits.selection = None;
                self.edits.dirty = false;
                self.view.pan = egui::Vec2::ZERO;
                self.view.align = true;
                self.update_texture(ctx);
            }
            Err(error) => self.fail(error),
        }
    }
    /// Opens the Edit pages dialog on the open document and loads its page thumbnails.
    pub(crate) fn edit_pages(&mut self) {
        let Some(path) = self.document.path.clone().filter(|_| self.multipage() && !self.background.busy)
        else {
            return;
        };
        let count = self.document.pages;
        let editor = PageEditor::new(path.clone(), count);
        let closed = editor.closed.clone();
        self.feedback.dialog = Some(Dialog::PageEditor(Box::new(editor)));
        let reporter = self.background.jobs.sender();
        self.background.jobs.spawn(move || {
            let thumbnail = |n: usize| {
                let pixels = backend::load_magick_page(&path, None, n)
                    .ok()
                    .filter(|_| !closed.load(Ordering::Relaxed))
                    .map(|loaded| Arc::new(crate::pixels::fit_within(&*loaded.pixels, 96, 96)));
                Message::PageThumbnail(path.clone(), n, pixels)
            };
            for n in 0..count - 1 {
                if closed.load(Ordering::Relaxed) {
                    return Message::PageThumbnail(path.clone(), n, None);
                }
                reporter.send(thumbnail(n));
            }
            thumbnail(count - 1)
        });
    }
    pub(crate) fn on_page_thumbnail(&mut self, path: PathBuf, page: usize, pixels: Option<Arc<RgbaImage>>) {
        if let (Some(Dialog::PageEditor(editor)), Some(pixels)) = (&mut self.feedback.dialog, pixels) {
            if editor.path == path {
                editor.arrived.push((page, pixels));
            }
        }
    }
    /// Writes `pages` as the document at `dest` in the background.
    pub(crate) fn save_pages(&mut self, pages: Vec<pages::NewPage>, dest: PathBuf) {
        let Some(document) = self.document.path.clone().filter(|_| !self.background.busy) else {
            return;
        };
        let quality = self.settings.save_quality;
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || {
            let result = pages::rebuild(&document, &pages, &dest, quality);
            Message::PagesSaved(dest, result)
        });
    }
    pub(crate) fn on_pages_saved(&mut self, path: PathBuf, result: error::Result<()>) {
        self.background.busy = false;
        match result {
            Ok(()) => {
                self.edits.dirty = false;
                self.open(path);
                self.toast(t("Pages saved."));
            }
            Err(error) => self.fail(error),
        }
    }
    /// Writes every page of the open document as PNG files to a folder the user picks.
    pub(crate) fn extract_pages(&mut self) {
        let Some(path) = self.document.path.clone().filter(|_| self.multipage() && !self.background.busy)
        else {
            return;
        };
        let Some(folder) =
            platform::file_dialog().set_directory(path.parent().unwrap_or(&path)).pick_folder()
        else {
            return;
        };
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.background.busy = true;
        self.background.saves.begin();
        self.background
            .jobs
            .spawn(move || Message::Export(pages::extract(&path, &folder, &stem).map(|_| ())));
    }
    /// Adds the image as the last page of a TIFF or PDF document the user picks.
    pub(crate) fn append_to_document(&mut self) {
        let Some(image) = self.document.image.clone().filter(|_| !self.background.busy) else {
            return;
        };
        let Some(document) = platform::file_dialog()
            .add_filter(t("TIFF or PDF document"), &["tif", "tiff", "pdf"])
            .pick_file()
        else {
            return;
        };
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || Message::Export(pages::append(&document, &image)));
    }
    /// Builds a TIFF or PDF document from `files` at a destination the user picks.
    pub(crate) fn create_document(&mut self, files: Vec<PathBuf>, format: Format) {
        if files.is_empty() || self.background.busy {
            return;
        }
        let mut dialog = platform::file_dialog()
            .set_file_name(format!("{}.{}", t("document"), format.ext()))
            .add_filter(format.name(), &[format.ext()]);
        if let Some(parent) = files[0].parent() {
            dialog = dialog.set_directory(parent);
        }
        let Some(dest) = dialog.save_file() else {
            return;
        };
        let quality = self.settings.save_quality;
        self.background.busy = true;
        self.background.saves.begin();
        let files = Arc::new(files);
        self.background.jobs.spawn(move || Message::Export(pages::combine(&files, &dest, format, quality)));
    }
}
