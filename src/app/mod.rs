pub(crate) mod actions;
pub(crate) mod dialogs;
mod input;
pub(crate) mod messages;
pub(crate) mod settings;
pub(crate) mod state;
pub(crate) mod ui;

use crate::{
    cat_icon, dialog_art, editor, error::Error, i18n, jobs, loader, model, paint, platform, save_guard,
    shortcuts, text_layer, tiles, ui_fonts, view_rotation,
};
use dialogs::Dialog;
use eframe::egui::{self, Color32, Key, Rect, Stroke, Vec2};
use messages::Message;
use settings::{Settings, SettingsPage, Theme};
use state::{AnimationState, Background, Chrome, Document, Edits, Feedback, Slideshow, ViewState};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use ui::TOOLBAR_BUTTON_SIZE;

/// The application: persistent settings, grouped runtime state and long-lived services.
pub(crate) struct App {
    pub(crate) settings: Settings,
    pub(crate) document: Document,
    pub(crate) edits: Edits,
    pub(crate) view: ViewState,
    pub(crate) chrome: Chrome,
    pub(crate) slideshow: Slideshow,
    pub(crate) animation: AnimationState,
    pub(crate) feedback: Feedback,
    pub(crate) background: Background,
    pub(crate) loader: loader::Loader,
    pub(crate) tiles: tiles::Renderer,
    pub(crate) logo: egui::TextureHandle,
    pub(crate) dialog_art: dialog_art::Cache,
    pub(crate) checker_texture: egui::TextureHandle,
    pub(crate) clipboard: Option<arboard::Clipboard>,
    /// False on Wayland, where winit delivers no dropped files.
    pub(crate) file_drop: bool,
    pub(crate) last_navigation: Instant,
}

impl App {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load(cc.storage);
        i18n::set_language(settings.language);
        ui_fonts::install(&cc.egui_ctx);
        platform::remember_parent(cc);
        cc.egui_ctx.set_theme(match settings.theme {
            Theme::Dark | Theme::Neon => egui::ThemePreference::Dark,
            Theme::Light => egui::ThemePreference::Light,
            Theme::System => egui::ThemePreference::System,
        });
        let mut app = Self {
            edits: Edits {
                editor: editor::Editor::new(),
                dirty: false,
                history: vec![],
                redo: vec![],
                selection: None,
                lossless: false,
                ratio: None,
                drag_start: None,
            },
            animation: AnimationState {
                current: None,
                generation: 0,
                index: 0,
                loops: 0,
                deadline: Instant::now(),
                paused: false,
            },
            file_drop: platform::supports_file_drop(cc),
            tiles: tiles::Renderer::default(),
            view: ViewState {
                fit: settings.fit,
                wheel_fit: settings.fit,
                zoom: 1.0,
                rotation: view_rotation::Rotation::default(),
                align: false,
                pan: Vec2::ZERO,
                canvas: Rect::NOTHING,
                shown: Rect::NOTHING,
                pixel_ratio: cc.egui_ctx.pixels_per_point(),
                zoom_notice: None,
            },
            settings,
            checker_texture: cc.egui_ctx.load_texture(
                "transparency-checker",
                egui::ColorImage {
                    size: [2, 2],
                    pixels: vec![
                        Color32::from_gray(170),
                        Color32::from_gray(220),
                        Color32::from_gray(220),
                        Color32::from_gray(170),
                    ],
                },
                egui::TextureOptions::NEAREST_REPEAT,
            ),
            dialog_art: dialog_art::Cache::default(),
            logo: cc.egui_ctx.load_texture(
                "lumeview-cat",
                egui::ColorImage::from_rgba_unmultiplied([128, 128], &cat_icon().rgba),
                egui::TextureOptions::LINEAR,
            ),
            document: Document::default(),
            chrome: Chrome {
                fullscreen: cc.egui_ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
                last_shown: None,
                opacity: 0.0,
                rect: Rect::NOTHING,
                hide_cursor: false,
                menu_bottom: 25.0,
            },
            feedback: Feedback {
                dialog: None,
                settings_page: SettingsPage::Appearance,
                error: None,
                notice: None,
            },
            background: Background {
                jobs: jobs::Jobs::new(cc.egui_ctx.clone()),
                busy: false,
                saves: save_guard::SaveGuard::default(),
                batch_progress: None,
                batch_cancel: None,
                force_close: false,
            },
            slideshow: Slideshow {
                active: false,
                paused: false,
                last_advance: Instant::now(),
                pause_down: false,
            },
            loader: loader::Loader::new(cc.egui_ctx.clone()),
            last_navigation: Instant::now(),
            clipboard: None,
        };
        cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(app.settings.show_title_bar));
        if let Some(p) = std::env::args_os().nth(1) {
            app.open(PathBuf::from(p));
        }
        app
    }
    pub(crate) fn toast(&mut self, s: impl Into<String>) {
        self.feedback.notice = Some((s.into(), Instant::now()));
    }
    /// Shows `error` in the error dialog, in the interface language.
    pub(crate) fn fail(&mut self, error: impl Into<Error>) {
        self.feedback.error = Some(error.into().user_message());
    }
    /// Sets the interface language, the egui theme and the visuals of the chosen theme.
    fn apply_language_and_theme(&self, ctx: &egui::Context) {
        i18n::set_language(self.settings.language);
        match self.settings.theme {
            Theme::Dark | Theme::Neon => ctx.set_theme(egui::ThemePreference::Dark),
            Theme::Light => ctx.set_theme(egui::ThemePreference::Light),
            Theme::System => ctx.set_theme(egui::ThemePreference::System),
        }
        let mut visuals =
            if ctx.theme() == egui::Theme::Light { egui::Visuals::light() } else { egui::Visuals::dark() };
        if self.settings.theme == Theme::Neon {
            let [r, g, b] = self.settings.neon_color;
            let neon = Color32::from_rgb(r, g, b);
            visuals.panel_fill = Color32::BLACK;
            visuals.window_fill = Color32::BLACK;
            visuals.extreme_bg_color = Color32::BLACK;
            visuals.window_stroke = Stroke::new(1.0_f32, neon);
            visuals.widgets.hovered.fg_stroke.color = neon;
            visuals.widgets.active.fg_stroke.color = neon;
            visuals.selection.bg_fill = neon.gamma_multiply(0.4);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
            visuals.hyperlink_color = neon;
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(12, 20, 18);
            visuals.widgets.hovered.bg_fill = neon.gamma_multiply(0.25);
            visuals.widgets.active.bg_fill = neon.gamma_multiply(0.4);
        }
        ctx.set_visuals(visuals);
    }
    /// Routes keys to the floating text or selection, cancels a selection gesture, or runs the shortcuts.
    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.edits.editor.text.is_some() {
            let typing = ctx.wants_keyboard_input();
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                    self.edits.editor.text.as_mut().unwrap().action = Some(false);
                } else if i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                    || (!typing && i.consume_key(egui::Modifiers::NONE, Key::Enter))
                {
                    self.edits.editor.text.as_mut().unwrap().action = Some(true);
                }
            });
        } else if self.edits.editor.floating.is_some() {
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                    self.edits.editor.selection_action = Some(false);
                } else if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                    self.edits.editor.selection_action = Some(true);
                }
            });
        } else if self.edits.editor.tool == paint::Tool::Select
            && self.edits.editor.start.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.edits.editor.reset_gesture();
        } else if self.edits.editor.start.is_none() {
            self.shortcuts(ctx);
        }
    }
    /// Shows the menu bar, toolbar and status bar, fading them in and out in fullscreen.
    fn window_chrome(&mut self, ctx: &egui::Context) {
        if !self.chrome.fullscreen {
            self.chrome.last_shown = None;
            self.chrome.opacity = 0.0;
            ctx.animate_bool_with_time(egui::Id::new("fullscreen_chrome_fade"), false, 0.0);
            self.menus(ctx);
            self.toolbar(ctx);
            self.status_bar(ctx);
        } else {
            let now = Instant::now();
            let pointer = ctx.input(|i| i.pointer.hover_pos());
            let corner = pointer.is_some_and(|p| p.x <= 32.0 && p.y <= 32.0 && p.x >= 0.0 && p.y >= 0.0);
            let on_controls = self.chrome.opacity > 0.05
                && pointer.is_some_and(|p| self.chrome.rect.expand(6.0).contains(p));
            let popup = ctx.memory(|m| m.any_popup_open());
            if corner || on_controls || (popup && self.chrome.last_shown.is_some()) {
                self.chrome.last_shown = Some(now);
            }
            let visible =
                self.chrome.last_shown.is_some_and(|last| now.duration_since(last) < Duration::from_secs(3));
            self.chrome.opacity =
                ctx.animate_bool_with_time(egui::Id::new("fullscreen_chrome_fade"), visible, 0.25);
            if self.chrome.opacity > 0.01 {
                self.menus(ctx);
                self.toolbar(ctx);
            }
            if let Some(last) = self.chrome.last_shown.filter(|_| visible) {
                ctx.request_repaint_after(Duration::from_secs(3).saturating_sub(now.duration_since(last)));
            }
        }
    }
    /// Shows the next GIF frame when its delay has passed.
    fn advance_animation(&mut self, ctx: &egui::Context) {
        if self.animation.current.is_some()
            && self.document.path.is_some()
            && !self.background.busy
            && self.document.loading.is_none()
        {
            if !self.animation.paused && self.feedback.dialog.is_none() && self.edits.selection.is_none() {
                let now = Instant::now();
                if now >= self.animation.deadline {
                    let animation = self.animation.current.as_ref().unwrap();
                    if self.animation.index + 1 == animation.frames.len() {
                        self.animation.loops += 1;
                        if animation.loops.is_some_and(|limit| self.animation.loops >= limit) {
                            self.animation.paused = true;
                        }
                    }
                    if !self.animation.paused {
                        self.animation.index = (self.animation.index + 1) % animation.frames.len();
                    }
                    self.document.image = Some(animation.frames[self.animation.index].0.clone());
                    self.animation.deadline = now + animation.frames[self.animation.index].1;
                    self.document.has_alpha =
                        self.document.image.as_ref().unwrap().pixels().any(|p| p[3] < 255);
                    self.update_texture(ctx);
                }
                ctx.request_repaint_after(self.animation.deadline.saturating_duration_since(now));
            } else {
                self.animation.deadline =
                    Instant::now() + self.animation.current.as_ref().unwrap().frames[self.animation.index].1;
            }
        }
    }
    /// Opens a text layer requested by the paint panel and applies or discards a finished one.
    fn apply_text_layer(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.edits.editor.text_requested) {
            if let Some(image) = &self.document.image {
                self.edits.editor.text = Some(text_layer::TextLayer::new(image, self.edits.editor.color));
                self.edits.selection = None;
                self.slideshow.active = false;
                self.animation.paused = true;
                ctx.request_repaint();
            }
        }
        if let Some(apply) = self.edits.editor.text.as_mut().and_then(|text| text.action.take()) {
            if let Some(text) = self.edits.editor.text.take() {
                if apply {
                    if let (Some(im), Some(pixels)) = (
                        self.document
                            .image
                            .clone()
                            .filter(|im| text.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, im))),
                        text.pixels,
                    ) {
                        self.background.busy = true;
                        self.background.jobs.spawn(move || {
                            let mut result = (*im).clone();
                            image::imageops::overlay(
                                &mut result,
                                &*pixels,
                                i64::from(text.position[0] - text.inset),
                                i64::from(text.position[1] - text.inset),
                            );
                            Message::Painted(im, Ok(result))
                        });
                    }
                }
            }
        }
    }
    /// Runs the crop and floating-selection requests made by the paint panel.
    fn apply_editor_requests(&mut self) {
        if std::mem::take(&mut self.edits.editor.crop_requested) {
            if self.edits.ratio.is_some() {
                self.begin_crop(self.edits.ratio, false);
            } else {
                self.edits.lossless = false;
                self.select_entire_image();
            }
        }
        match self.edits.editor.crop_ratio_requested.take() {
            Some(editor::CropRatioRequest::Set(ratio)) => self.begin_crop(ratio, false),
            Some(editor::CropRatioRequest::Invert) => self.invert_crop_ratio(),
            None => {}
        }
        if let Some(apply) = self.edits.editor.selection_action.take() {
            if let Some(floating) = self.edits.editor.floating.take() {
                if apply && floating.offset != [0, 0] {
                    if let Some(im) =
                        self.document.image.clone().filter(|im| {
                            floating.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, im))
                        })
                    {
                        self.background.busy = true;
                        self.background.jobs.spawn(move || {
                            let pixels =
                                paint::transfer(&im, floating.source, floating.offset, floating.copy);
                            Message::Painted(im, Ok(pixels))
                        });
                    }
                }
            }
            self.edits.editor.reset_gesture();
        }
    }
    /// Advances the slideshow, wrapping around at the end of the folder.
    fn advance_slideshow(&mut self) {
        if self.slideshow.active
            && !self.slideshow.paused
            && !self.background.busy
            && self.document.loading.is_none()
            && self.feedback.dialog.is_none()
            && self.feedback.error.is_none()
            && self.slideshow.last_advance.elapsed().as_secs_f32() >= self.settings.slide_seconds
        {
            if self.document.index + 1 >= self.document.files.len() {
                self.document.index = 0;
                if let Some(p) = self.document.files.first().cloned() {
                    self.request_load(p);
                }
            } else {
                self.navigate(1);
            }
            self.slideshow.last_advance = Instant::now();
        }
    }
    /// Sets the window title from the file name, dimensions, zoom and position in the folder.
    fn window_title(&self, ctx: &egui::Context) {
        let (w, h) = self.dimensions();
        let s = model::display_scale(
            self.view.fit,
            self.view_dimensions(),
            (self.view.canvas.width(), self.view.canvas.height()),
            self.view.zoom,
            self.view.pixel_ratio,
        )
        .0;
        let filename = self.display_name();
        let title = if self.document.image.is_some() {
            format!(
                "{filename}{} · {w} × {h} · {:.0}%{} — LumeView",
                if self.edits.dirty { " *" } else { "" },
                s * self.view.pixel_ratio * 100.0,
                if self.document.files.is_empty() {
                    String::new()
                } else {
                    format!(" · {}/{}", self.document.index + 1, self.document.files.len())
                }
            )
        } else {
            "LumeView".into()
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        shortcuts::set_current(&self.settings.shortcuts);
        let down = platform::pause_key_down();
        if down
            && !self.slideshow.pause_down
            && self.slideshow.active
            && ctx.input(|i| i.viewport().focused.unwrap_or(false))
        {
            self.slideshow.paused = !self.slideshow.paused;
            self.slideshow.last_advance = Instant::now();
        }
        self.slideshow.pause_down = down;
        self.apply_language_and_theme(ctx);
        if ctx.input(|i| i.viewport().close_requested())
            && !self.background.force_close
            && (self.background.saves.active() || self.edits.dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.background.saves.active() || !matches!(self.feedback.dialog, Some(Dialog::Unsaved(..))) {
                self.close_program(ctx);
            }
        }
        self.view.pixel_ratio = ctx.pixels_per_point();
        self.handle_messages(ctx);
        self.keyboard(ctx);
        self.window_chrome(ctx);
        self.advance_animation(ctx);
        self.edits.editor.sync_crop(self.edits.ratio, self.dimensions());
        if !self.chrome.fullscreen {
            let toolbar_height = if self.settings.show_toolbar { TOOLBAR_BUTTON_SIZE } else { 0.0 };
            self.edits.editor.panel(
                ctx,
                self.document.image.is_some() && !self.background.busy && self.document.loading.is_none(),
                self.chrome.menu_bottom + toolbar_height,
            );
        }
        self.apply_text_layer(ctx);
        self.apply_editor_requests();
        self.canvas(ctx);
        self.show_dialogs(ctx);
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone())) {
            if !self.background.busy
                && !self.edits.editor.pending()
                && !matches!(self.feedback.dialog, Some(Dialog::Delete(..)))
            {
                self.open(p);
            }
        }
        self.advance_slideshow();
        ctx.set_cursor_icon(
            if self.chrome.fullscreen
                && self.chrome.hide_cursor
                && self.feedback.dialog.is_none()
                && self.chrome.opacity <= 0.01
            {
                egui::CursorIcon::None
            } else {
                egui::CursorIcon::Default
            },
        );
        self.window_title(ctx);
        if self.background.busy
            || self.document.loading.is_some()
            || self.slideshow.active
            || self
                .feedback
                .notice
                .as_ref()
                .map(|(_, t)| t.elapsed() < Duration::from_secs(4))
                .unwrap_or(false)
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.save(storage);
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        platform::release_print_files();
    }
}
