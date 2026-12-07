//! Opening, loading, installing and navigating the shown document, and leaving the program.

use crate::{
    animation,
    app::{
        dialogs::{Dialog, PendingAction, Unsaved},
        messages::Message,
        App,
    },
    backend::Loaded,
    comic,
    error::Error,
    i18n::t,
    loader,
    model::{self, Fit},
    platform,
};
use eframe::egui::{self, Vec2};
use std::{path::PathBuf, sync::Arc, time::Instant};

impl App {
    pub(crate) fn source_path(&self) -> Option<PathBuf> {
        self.document.book.as_ref().map(|b| b.source.clone()).or_else(|| self.document.path.clone())
    }
    pub(crate) fn display_name(&self) -> String {
        if let Some(b) = &self.document.book {
            return format!(
                "{} — {}",
                b.source.file_name().unwrap_or_default().to_string_lossy(),
                b.names.get(self.document.index).cloned().unwrap_or_default()
            );
        }
        self.document
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("Untitled image"))
    }
    pub(crate) fn confirm_abandon(&mut self, action: PendingAction) -> bool {
        if !self.edits.dirty {
            return false;
        }
        self.slideshow.active = false;
        self.feedback.dialog = Some(Dialog::Unsaved(Unsaved { action: Some(action), cancel_selected: true }));
        true
    }
    pub(crate) fn close_program(&mut self, ctx: &egui::Context) {
        if self.background.force_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.background.saves.active() {
            if !matches!(self.feedback.dialog, Some(Dialog::Saving { .. })) {
                self.feedback.dialog = Some(Dialog::Saving { close_selected: false });
            }
            return;
        }
        if !self.confirm_abandon(PendingAction::Close) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    pub(crate) fn open(&mut self, p: PathBuf) {
        if self.confirm_abandon(PendingAction::Open(p.clone())) {
            return;
        }
        if !p.is_file() {
            self.fail(Error::Message("File not found."));
            return;
        }
        let p = std::path::absolute(&p).unwrap_or(p);
        self.loader.invalidate();
        self.document.texture_cache.clear();
        if comic::supported(&p) {
            self.document.loading = None;
            self.background.busy = true;
            self.background.jobs.spawn(move || Message::Book(comic::Book::open(p)));
            return;
        }
        self.document.book = None;
        self.document.files = model::folder_files(&p, self.settings.sort);
        self.document.index = self.document.files.iter().position(|x| x == &p).unwrap_or(0);
        self.request_load(p);
    }
    pub(crate) fn request_load(&mut self, p: PathBuf) {
        if self.document.book.is_none()
            && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico"))
            && p.is_file()
        {
            self.open(p);
            return;
        }
        if self.confirm_abandon(PendingAction::Load(p.clone())) {
            if let Some(path) = &self.document.path {
                self.document.index =
                    self.document.files.iter().position(|f| f == path).unwrap_or(self.document.index);
            }
            return;
        }
        if self.background.busy {
            return;
        }
        self.animation.stop();
        self.animation.generation = self.animation.generation.wrapping_add(1);
        if !self.settings.lock_zoom {
            self.view.fit = self.view.wheel_fit;
            self.view.zoom = 1.0;
        }
        // Keep the currently displayed page in place while the next one loads.
        // install_prepared resets the new page and aligns width-fit at the top
        // before its first canvas paint.
        if self.view.fit != Fit::Width && !self.settings.keep_scroll {
            self.view.pan = Vec2::ZERO;
        }
        self.view.zoom_notice = None;
        self.last_navigation = Instant::now();
        self.tiles.clear();
        self.edits.selection = None;
        self.edits.lossless = false;
        let (id, cached) = self.loader.request(p.clone());
        if let Some(im) = cached {
            let ctx = self.loader.context();
            self.install_prepared(&ctx, p, im);
        } else {
            self.document.loading = Some((id, Instant::now()));
        }
    }
    pub(crate) fn install(&mut self, ctx: &egui::Context, p: PathBuf, loaded: Loaded) {
        self.loader.invalidate();
        self.document.texture_cache.clear();
        let im = self.loader.prepare(loaded);
        self.install_prepared(ctx, p, im);
    }
    pub(crate) fn install_prepared(&mut self, ctx: &egui::Context, p: PathBuf, im: Arc<loader::Prepared>) {
        self.animation.stop();
        self.animation.generation = self.animation.generation.wrapping_add(1);
        let may_animate = p
            .extension()
            .is_some_and(|e| ["gif", "webp", "png", "apng"].iter().any(|a| e.eq_ignore_ascii_case(a)));
        if self.document.book.is_none() && may_animate && animation::is_animated(&p) {
            let (path, generation) = (p.clone(), self.animation.generation);
            self.background.jobs.spawn(move || Message::Animation(generation, animation::load(&path)));
        }
        self.document.loading = None;
        self.tiles.clear();
        self.document.path = if self.document.book.is_none() { Some(p) } else { None };
        self.document.jpeg = if self.document.book.is_none() { im.loaded.jpeg } else { None };
        self.document.has_alpha = im.has_alpha;
        self.document.file_bytes = im.file_bytes;
        self.document.created = im.created.map(|time| {
            chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M:%S").to_string()
        });
        self.document.image = Some(im.loaded.pixels.clone());
        self.edits.dirty = false;
        self.edits.history.clear();
        self.edits.redo.clear();
        self.edits.selection = None;
        if !self.settings.keep_scroll {
            self.view.pan = Vec2::ZERO;
            self.view.align = true;
        }
        self.document.page = 0;
        self.document.pages = 0;
        if let Some(path) = self.document.path.clone() {
            crate::app::settings::remember(&mut self.settings.recent, &path);
            if crate::pages::multipage(&path) {
                self.background.jobs.spawn(move || Message::Pages(path.clone(), crate::pages::count(&path)));
            }
        }

        if let Some((_, texture)) =
            self.document.texture_cache.iter().find(|(serial, _)| *serial == im.serial)
        {
            self.document.texture = Some(texture.clone());
        } else {
            let texture = ctx.load_texture(
                "image",
                egui::ImageData::Color(im.display.clone()),
                egui::TextureOptions::LINEAR,
            );
            self.document.texture_cache.push_back((im.serial, texture.clone()));
            self.document.texture = Some(texture);
            while self.document.texture_cache.len() > 3 {
                self.document.texture_cache.pop_front();
            }
        }
        let paths: Vec<_> = model::prefetch_indices(self.document.index, self.document.files.len())
            .into_iter()
            .map(|n| self.document.files[n].clone())
            .collect();
        if !paths.is_empty() {
            self.loader.prefetch(paths);
        }
        if self.settings.fit_window_to_images && !self.slideshow.active {
            self.fit_window_to_image(ctx);
        }
    }
    pub(crate) fn update_texture(&mut self, ctx: &egui::Context) {
        self.tiles.clear();
        if let Some(im) = &self.document.image {
            let limit = ctx.input(|i| i.max_texture_side) as u32;
            let (ci, has_alpha) = crate::pixels::display_image(im, limit);
            self.document.has_alpha = has_alpha;
            // Never mutate a texture retained for the original cached image.
            self.document.texture = Some(ctx.load_texture("edited", ci, egui::TextureOptions::LINEAR));
        }
    }
    pub(crate) fn navigate(&mut self, delta: isize) {
        if self.feedback.dialog.is_none() && self.confirm_abandon(PendingAction::Navigate(delta)) {
            return;
        }
        if self.feedback.dialog.is_some() {
            return;
        }
        if self.document.files.is_empty() {
            return;
        }
        if self.document.book.is_none()
            && !self.settings.auto_restart
            && model::at_folder_end(self.document.index, delta, self.document.files.len())
        {
            self.feedback.dialog = Some(Dialog::FolderEnd { selected: 0 });
            return;
        }
        self.document.index = model::next_index(self.document.index, delta, self.document.files.len());
        self.request_load(self.document.files[self.document.index].clone());
        self.slideshow.last_advance = Instant::now();
    }
    pub(crate) fn choose_open(&mut self) {
        if let Some(p) = platform::file_dialog()
            .add_filter(
                t("Images"),
                &[
                    "jpg", "jpeg", "png", "webp", "jxl", "avif", "gif", "bmp", "tif", "tiff", "heic", "ico",
                    "svg", "svgz", "cbz",
                ],
            )
            .add_filter(t("Additional formats (ImageMagick)"), model::EXTRA_EXTENSIONS)
            .pick_file()
        {
            self.open(p);
        }
    }
}
