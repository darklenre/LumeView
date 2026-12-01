//! Keyboard input: keys for the floating text and selection of the paint tools, then the
//! shortcut dispatch. The pointer input of the paint tools is in [`paint`].

mod paint;

use crate::{
    app::{
        actions::FITS,
        dialogs::{Dialog, GoTo, Rename, Resize},
        App,
    },
    backend::Format,
    effects,
    model::{self, Fit, RATIOS},
    paint::Tool,
    shortcuts::{self, Action},
};
use eframe::egui::{self, Key, Vec2};
use std::{sync::atomic::Ordering, time::Instant};

impl App {
    /// Routes keys to the floating text or selection, cancels a selection gesture, or runs the shortcuts.
    pub(super) fn keyboard(&mut self, ctx: &egui::Context) {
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
        } else if self.edits.editor.tool == Tool::Select
            && self.edits.editor.start.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.edits.editor.reset_gesture();
        } else if self.edits.editor.start.is_none() {
            self.shortcuts(ctx);
        }
    }
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        // egui-winit consumes the press of Ctrl+V for text paste, even if
        // the clipboard only holds an image. Its release still carries modifiers.
        let paste = events.iter().any(|e| match e {
            egui::Event::Paste(_) => true,
            egui::Event::Key { key: Key::V, pressed: false, modifiers, .. } => {
                modifiers.command || modifiers.ctrl
            }
            _ => false,
        });
        if paste
            && self.feedback.dialog.is_none()
            && self.feedback.error.is_none()
            && !self.background.busy
            && !ctx.wants_keyboard_input()
        {
            self.clipboard_paste(ctx);
        }
        for e in events {
            if self.clipboard_event(ctx, &e) {
                continue;
            }
            let egui::Event::Key { key, pressed: true, modifiers: m, repeat, .. } = e else {
                continue;
            };
            if self.intercept_key(ctx, key, m, repeat) {
                continue;
            }
            if let Some(action) = self.key_action(key, m) {
                self.press(ctx, action, repeat);
            }
        }
    }
    /// Handles the clipboard events Copy, Cut (Shift+Delete) and Paste while no dialog, error or
    /// text field has the keyboard. Returns true when the event was consumed.
    fn clipboard_event(&mut self, ctx: &egui::Context, e: &egui::Event) -> bool {
        if self.feedback.dialog.is_none()
            && self.feedback.error.is_none()
            && !self.background.busy
            && !ctx.wants_keyboard_input()
        {
            match e {
                egui::Event::Copy => {
                    self.clipboard_copy();
                    return true;
                }
                egui::Event::Cut
                    if ctx.input(|i| {
                        model::shift_delete_cut(
                            i.modifiers.shift,
                            i.modifiers.ctrl || i.modifiers.command,
                            i.modifiers.alt,
                        )
                    }) =>
                {
                    if self.document.loading.is_none() {
                        self.confirm_delete(true);
                    }
                    return true;
                }
                egui::Event::Paste(_) => return true,
                _ => {}
            }
        }
        false
    }
    /// Handles keys that take precedence over the shortcut registry: error and dialog dismissal,
    /// F12 (even in a text field), keys for a focused text field and the paint tool keys.
    /// Returns true when the key was consumed.
    fn intercept_key(&mut self, ctx: &egui::Context, key: Key, m: egui::Modifiers, repeat: bool) -> bool {
        if self.feedback.error.is_some() {
            if key == Key::Escape || key == Key::Enter {
                self.feedback.error = None;
            }
            return true;
        }
        if self.feedback.dialog.is_some() {
            if key == Key::Escape {
                if matches!(self.feedback.dialog, Some(Dialog::Saving { .. })) {
                    self.background.saves.cancel_wait();
                }
                self.feedback.dialog = None;
            }
            return true;
        }
        if key == Key::F12 && !m.ctrl && !m.alt && !m.shift && !repeat {
            self.perform(Action::PaintPanel, ctx);
            return true;
        }
        if ctx.wants_keyboard_input() {
            return true;
        }
        if self.edits.editor.enabled && !self.chrome.fullscreen {
            if let Some(tool) = self.edits.editor.shortcut_tool(key, m) {
                if !repeat
                    && !self.background.busy
                    && self.document.loading.is_none()
                    && self.edits.editor.start.is_none()
                    && !self.edits.editor.pending()
                {
                    self.edits.editor.select_tool(tool);
                }
                return true;
            }
        }
        false
    }
    /// The action of a key press under the user's remaps. Any key resumes a paused slideshow,
    /// except the pause key itself and default keys whose action was remapped to another key.
    fn key_action(&mut self, key: Key, m: egui::Modifiers) -> Option<Action> {
        if self.slideshow.active
            && self.slideshow.paused
            && shortcuts::remap(key, m, &self.settings.shortcuts).is_some_and(|(key, _)| key != Key::F9)
        {
            self.slideshow.paused = false;
            self.slideshow.last_advance = Instant::now();
        }
        shortcuts::action_for(key, m, &self.settings.shortcuts)
    }
    /// Runs the action of a key press, unless a background job or a decode blocks it or the
    /// press is a key repeat of an action that runs once per press.
    fn press(&mut self, ctx: &egui::Context, action: Action, repeat: bool) {
        if self.background.busy && !runs_while_busy(action) {
            return;
        }
        // Keep navigation responsive, but never edit the previously displayed file
        // while a different file is being decoded.
        if self.document.loading.is_some() && !runs_while_loading(action) {
            return;
        }
        match action {
            Action::ScrollPage(direction, _) if self.step_animation(ctx, direction as isize) => {}
            Action::ScrollPage(direction, m) => self.page_scroll(direction, m, repeat),
            _ if repeat && !repeats(action) => {}
            _ => self.perform(action, ctx),
        }
    }
    /// Runs `action` once.
    pub(super) fn perform(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Cancel => self.cancel(ctx),
            Action::Confirm => self.confirm(ctx),
            Action::ToggleFullscreen => self.toggle_fullscreen(ctx),
            Action::ToggleArtTitle => {
                if self.chrome.fullscreen {
                    self.settings.show_art_title = !self.settings.show_art_title;
                }
            }
            Action::PaintPanel => {
                if !self.background.busy && self.edits.editor.start.is_none() {
                    self.edits.editor.enabled = !self.edits.editor.enabled;
                }
            }
            Action::Jump(amount) => self.navigate(amount),
            Action::Open => self.choose_open(),
            Action::Print => self.print_image(),
            Action::SelectAll => self.select_entire_image(),
            Action::Copy => self.clipboard_copy(),
            Action::Paste => self.clipboard_paste(ctx),
            Action::ApplyCrop => self.apply_crop(ctx),
            Action::Undo => self.undo(ctx),
            Action::Redo => self.redo(ctx),
            Action::OriginalSize => self.set_fit(Fit::Original),
            Action::Grayscale => self.apply_effect(effects::Effect::Grayscale),
            Action::Negative => self.apply_effect(effects::Effect::Negative),
            Action::AutoAdjustColors => self.apply_effect(effects::Effect::AutoLevels),
            Action::Sharpen => self.apply_last_effect(effects::Effect::Sharpen(0)),
            Action::RedEye => self.apply_last_effect(effects::Effect::RedEye(effects::EyeColor::Red)),
            Action::Cut => self.cut(ctx, false),
            Action::CustomSelection => self.custom_selection_dialog(),
            Action::AutoCrop => self.auto_crop(ctx, false),
            Action::SaveSelection => self.save_selection_as(),
            Action::ClearDisplay => self.clear_display(),
            Action::FineRotation => self.geometry_dialog(crate::app::dialogs::geometry::ROTATION),
            Action::Frame => self.geometry_dialog(crate::app::dialogs::geometry::FRAME),
            Action::InsertText => self.insert_text(),
            Action::LockZoom => {
                self.settings.lock_zoom = !self.settings.lock_zoom;
                self.toast(if self.settings.lock_zoom {
                    "Zoom locked between images."
                } else {
                    "Zoom unlocked."
                });
            }
            Action::KeepScroll => {
                self.settings.keep_scroll = !self.settings.keep_scroll;
                self.toast(if self.settings.keep_scroll {
                    "The scroll position is kept between images."
                } else {
                    "The scroll position resets between images."
                });
            }
            Action::PauseAnimation => {
                if self.animation.current.is_some() {
                    self.animation.paused = !self.animation.paused;
                    self.animation.loops = 0;
                }
            }
            Action::Histogram => self.chrome.histogram = !self.chrome.histogram,
            Action::Capture => self.feedback.dialog = Some(Dialog::Capture(Default::default())),
            Action::LosslessOperations => {
                if self.document.path.as_deref().is_some_and(crate::app::actions::is_jpeg) {
                    self.feedback.dialog = Some(Dialog::Lossless(Default::default()));
                }
            }
            Action::GoTo => {
                if !self.document.files.is_empty() {
                    self.feedback.dialog = Some(Dialog::GoTo(GoTo { number: String::new(), focus: true }));
                }
            }
            Action::NewImage => {
                self.feedback.dialog =
                    Some(Dialog::NewImage(crate::app::dialogs::NewImage::new(self.dimensions())))
            }
            Action::Resize => self.resize_dialog(),
            Action::Save => self.save_original(),
            Action::LosslessCrop => {
                self.begin_crop(RATIOS[self.settings.ratio.min(RATIOS.len() - 1)].1, true)
            }
            Action::NewWindow => self.new_window(),
            Action::RandomImage => self.random_image(),
            Action::Search => self.feedback.dialog = Some(Dialog::Search(String::new())),
            Action::Slideshow => {
                self.slideshow.active = !self.slideshow.active;
                self.slideshow.paused = false;
                self.slideshow.last_advance = Instant::now();
            }
            Action::FirstImage => self.navigate(-(self.document.index as isize)),
            Action::LastImage => {
                self.navigate(self.document.files.len() as isize - 1 - self.document.index as isize)
            }
            Action::PreviousImage => {
                if !self.step_page(-1) {
                    self.navigate(-1)
                }
            }
            Action::NextImage => {
                if !self.step_page(1) {
                    self.navigate(1)
                }
            }
            Action::SkipForward => {
                if self.edits.selection.is_none() {
                    self.navigate(5);
                }
            }
            Action::SkipBack => {
                if self.edits.selection.is_none() {
                    self.navigate(-5);
                }
            }
            Action::Arrow(key, m) => self.arrow(key, m),
            Action::Help => self.feedback.dialog = Some(Dialog::Help),
            Action::Rename => self.rename_dialog(),
            Action::Reload => {
                if let Some(p) = self.source_path() {
                    self.open(p);
                }
            }
            Action::MoveFile => self.move_file(false),
            Action::CopyFile => self.move_file(true),
            Action::ToggleCursor => self.chrome.hide_cursor = !self.chrome.hide_cursor,
            // F9 pauses on every platform; the Pause key also works on Windows.
            Action::PauseSlideshow => {
                if self.slideshow.active {
                    self.slideshow.paused = !self.slideshow.paused;
                    self.slideshow.last_advance = Instant::now();
                }
            }
            Action::Preferences => self.feedback.dialog = Some(Dialog::Settings),
            Action::ToggleZoomAlignment => self.toggle_zoom_alignment(),
            Action::RotateViewRight => {
                if self.document.image.is_some() {
                    self.rotate_view(Some(true));
                }
            }
            Action::RotateViewLeft => {
                if self.document.image.is_some() {
                    self.rotate_view(Some(false));
                }
            }
            Action::Information => self.show_information(),
            Action::ExportJpeg => self.export_dialog(Format::Jpeg),
            Action::ExportWebp => self.export_dialog(Format::Webp),
            Action::ExportPng => self.export_dialog(Format::Png),
            Action::ExportJxl => self.export_dialog(Format::Jxl),
            Action::Trash => self.confirm_delete(false),
            Action::DeletePermanently => self.confirm_delete(true),
            Action::ZoomIn | Action::ZoomOut if self.slideshow.active => {
                let step = if action == Action::ZoomIn { -0.5 } else { 0.5 };
                self.settings.slide_seconds = (self.settings.slide_seconds + step).clamp(0.5, 60.0);
                self.toast(format!(
                    "{}: {:.1} s",
                    crate::i18n::t("Time per image"),
                    self.settings.slide_seconds
                ));
            }
            Action::ZoomIn => self.zoom_by(1.25),
            Action::ZoomOut => self.zoom_by(0.8),
            Action::ScrollPage(direction, m) => self.page_scroll(direction, m, false),
            Action::Home => {
                if self.view.fit == Fit::Custom || self.view.fit == Fit::Original {
                    self.view.pan.x = 0.0;
                } else {
                    self.navigate(-(self.document.index as isize));
                }
            }
            Action::Fit(n) => self.set_fit(FITS[n - 1].1),
        }
    }
    /// Esc: stops a running batch, otherwise cancels the selection, leaves fullscreen or closes.
    fn cancel(&mut self, ctx: &egui::Context) {
        if let Some(cancel) = &self.background.batch_cancel {
            cancel.store(true, Ordering::Relaxed);
            self.toast("Canceling after the current image");
            return;
        }
        if self.edits.straighten {
            self.edits.straighten = false;
        } else if self.edits.selection.take().is_some() {
            self.edits.lossless = false;
        } else if self.chrome.fullscreen {
            self.toggle_fullscreen(ctx);
            self.slideshow.active = false;
        } else {
            self.close_program(ctx);
        }
    }
    /// Enter: applies the selected crop, or toggles fullscreen without a selection.
    fn confirm(&mut self, ctx: &egui::Context) {
        if self.edits.selection.is_some() {
            if !self.background.busy && self.document.loading.is_none() {
                self.apply_crop(ctx);
            }
        } else {
            self.toggle_fullscreen(ctx);
        }
    }
    fn resize_dialog(&mut self) {
        let (w, h) = self.dimensions();
        self.feedback.dialog = Some(Dialog::Resize(Resize::new((w, h))));
    }
    fn rename_dialog(&mut self) {
        if let Some(p) = &self.document.path {
            self.feedback.dialog = Some(Dialog::Rename(Rename {
                name: p.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                extension: p.extension().unwrap_or_default().to_string_lossy().into_owned(),
                focus: true,
            }));
        }
    }
    /// Opens the current file in a new process.
    fn new_window(&mut self) {
        if let Some(p) = &self.document.path {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.arg(p);
            if let Err(e) = c.spawn() {
                self.fail(e);
            }
        }
    }
    pub(crate) fn random_image(&mut self) {
        if !self.document.files.is_empty() {
            let n = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos() as usize
                % self.document.files.len();
            self.navigate(n as isize - self.document.index as isize);
        }
    }
    fn arrow(&mut self, key: Key, m: egui::Modifiers) {
        let (dx, dy) = match key {
            Key::ArrowLeft => (-1, 0),
            Key::ArrowRight => (1, 0),
            Key::ArrowUp => (0, -1),
            _ => (0, 1),
        };
        if let Some(mut c) = self.edits.selection {
            let delta = self.view.rotation.inverse().vector(Vec2::new(dx as f32, dy as f32));
            let (dx, dy) = (delta.x as i32, delta.y as i32);
            let (w, h) = self.dimensions();
            let amount = if m.shift { 10 } else { 1 };
            let (dx, dy) = (dx * amount, dy * amount);
            if m.ctrl || m.command {
                let r = c.w as f32 / c.h as f32;
                let nh = if dy != 0 {
                    (c.h as i32 + dy).max(1) as u32
                } else {
                    ((c.w as i32 + dx).max(1) as f32 / r).round().max(1.0) as u32
                };
                c.h = nh.min(h - c.y);
                c.w = (c.h as f32 * r).round().max(1.0) as u32;
                if c.w > w - c.x {
                    c.w = w - c.x;
                    c.h = (c.w as f32 / r).round().max(1.0) as u32;
                }
            } else if m.alt {
                c.w = (c.w as i64 + dx as i64).clamp(1, (w - c.x) as i64) as u32;
                c.h = (c.h as i64 + dy as i64).clamp(1, (h - c.y) as i64) as u32;
                self.edits.ratio = None;
            } else {
                let step = if self.edits.lossless {
                    self.document.jpeg.map(|j| if dx != 0 { j.mcu.0 } else { j.mcu.1 }).unwrap_or(1) as i64
                } else {
                    1
                };
                c.x = (c.x as i64 + dx as i64 * step).clamp(0, (w - c.w) as i64) as u32;
                c.y = (c.y as i64 + dy as i64 * step).clamp(0, (h - c.h) as i64) as u32;
            }
            self.edits.selection = Some(c);
            self.align_selection();
        } else if dx != 0 {
            self.navigate(dx as isize * if m.ctrl { 5 } else { 1 });
        } else {
            self.view.pan.y -= dy as f32 * 40.0;
        }
    }
    fn page_scroll(&mut self, direction: i32, modifiers: egui::Modifiers, repeat: bool) {
        if self.edits.selection.is_some() {
            self.arrow(if direction > 0 { Key::ArrowDown } else { Key::ArrowUp }, modifiers);
            return;
        }
        if self.document.loading.is_some() {
            if !repeat {
                self.navigate(direction as isize);
            }
            return;
        }
        let (w, h) = self.view_dimensions();
        let (_, sy) = model::display_scale(
            self.view.fit,
            (w, h),
            (self.view.canvas.width(), self.view.canvas.height()),
            self.view.zoom,
            self.view.pixel_ratio,
        );
        let limit = ((h as f32 * sy - self.view.canvas.height()) / 2.0).max(0.0);
        let (pan, next) =
            model::page_step(self.view.pan.y, limit, self.view.canvas.height(), direction, repeat);
        self.view.pan.y = pan;
        if next {
            self.navigate(direction as isize);
        }
    }
}

/// Actions that run while a background job is busy.
fn runs_while_busy(action: Action) -> bool {
    matches!(action, Action::Cancel | Action::Confirm | Action::ToggleFullscreen | Action::ToggleArtTitle)
}

/// Actions that run while another file is being decoded: navigation, reload, open, help and the
/// actions that run while busy.
fn runs_while_loading(action: Action) -> bool {
    runs_while_busy(action)
        || matches!(
            action,
            Action::Arrow(..)
                | Action::NextImage
                | Action::PreviousImage
                | Action::SkipForward
                | Action::SkipBack
                | Action::ScrollPage(..)
                | Action::Home
                | Action::FirstImage
                | Action::LastImage
                | Action::Jump(_)
                | Action::Fit(_)
                | Action::Reload
                | Action::Open
                | Action::Help
        )
}

/// Whether a held key repeats `action`; the others run once per press.
fn repeats(action: Action) -> bool {
    !matches!(
        action,
        Action::Confirm
            | Action::ToggleArtTitle
            | Action::PauseSlideshow
            | Action::ToggleZoomAlignment
            | Action::RotateViewRight
            | Action::RotateViewLeft
            | Action::ExportJxl
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    /// One action of every variant, in declaration order. The match fails to compile when a
    /// variant is added, so the list must be extended with it.
    fn every_action() -> Vec<Action> {
        let actions = vec![
            Action::RotateViewRight,
            Action::RotateViewLeft,
            Action::Open,
            Action::Save,
            Action::ExportJpeg,
            Action::ExportWebp,
            Action::ExportPng,
            Action::ExportJxl,
            Action::Print,
            Action::Information,
            Action::Preferences,
            Action::Rename,
            Action::Reload,
            Action::MoveFile,
            Action::CopyFile,
            Action::ToggleFullscreen,
            Action::Undo,
            Action::Redo,
            Action::ApplyCrop,
            Action::Resize,
            Action::Grayscale,
            Action::Negative,
            Action::Sharpen,
            Action::AutoAdjustColors,
            Action::RedEye,
            Action::Cut,
            Action::CustomSelection,
            Action::AutoCrop,
            Action::SaveSelection,
            Action::ClearDisplay,
            Action::FineRotation,
            Action::Frame,
            Action::NewImage,
            Action::InsertText,
            Action::LockZoom,
            Action::KeepScroll,
            Action::PauseAnimation,
            Action::Histogram,
            Action::GoTo,
            Action::LosslessOperations,
            Action::Capture,
            Action::Search,
            Action::RandomImage,
            Action::Slideshow,
            Action::PauseSlideshow,
            Action::Help,
            Action::ToggleZoomAlignment,
            Action::Cancel,
            Action::Confirm,
            Action::ToggleArtTitle,
            Action::PaintPanel,
            Action::ToggleCursor,
            Action::Trash,
            Action::DeletePermanently,
            Action::ZoomIn,
            Action::ZoomOut,
            Action::SelectAll,
            Action::Copy,
            Action::Paste,
            Action::OriginalSize,
            Action::LosslessCrop,
            Action::NewWindow,
            Action::FirstImage,
            Action::LastImage,
            Action::PreviousImage,
            Action::NextImage,
            Action::SkipForward,
            Action::SkipBack,
            Action::Jump(3),
            Action::Arrow(Key::ArrowLeft, Modifiers::SHIFT),
            Action::ScrollPage(1, Modifiers::NONE),
            Action::Home,
            Action::Fit(2),
        ];
        for action in &actions {
            match action {
                Action::RotateViewRight
                | Action::RotateViewLeft
                | Action::Open
                | Action::Save
                | Action::ExportJpeg
                | Action::ExportWebp
                | Action::ExportPng
                | Action::ExportJxl
                | Action::Print
                | Action::Information
                | Action::Preferences
                | Action::Rename
                | Action::Reload
                | Action::MoveFile
                | Action::CopyFile
                | Action::ToggleFullscreen
                | Action::Undo
                | Action::Redo
                | Action::ApplyCrop
                | Action::Resize
                | Action::Grayscale
                | Action::Negative
                | Action::Sharpen
                | Action::AutoAdjustColors
                | Action::RedEye
                | Action::Cut
                | Action::CustomSelection
                | Action::AutoCrop
                | Action::SaveSelection
                | Action::ClearDisplay
                | Action::FineRotation
                | Action::Frame
                | Action::NewImage
                | Action::InsertText
                | Action::LockZoom
                | Action::KeepScroll
                | Action::PauseAnimation
                | Action::Histogram
                | Action::GoTo
                | Action::LosslessOperations
                | Action::Capture
                | Action::Search
                | Action::RandomImage
                | Action::Slideshow
                | Action::PauseSlideshow
                | Action::Help
                | Action::ToggleZoomAlignment
                | Action::Cancel
                | Action::Confirm
                | Action::ToggleArtTitle
                | Action::PaintPanel
                | Action::ToggleCursor
                | Action::Trash
                | Action::DeletePermanently
                | Action::ZoomIn
                | Action::ZoomOut
                | Action::SelectAll
                | Action::Copy
                | Action::Paste
                | Action::OriginalSize
                | Action::LosslessCrop
                | Action::NewWindow
                | Action::FirstImage
                | Action::LastImage
                | Action::PreviousImage
                | Action::NextImage
                | Action::SkipForward
                | Action::SkipBack
                | Action::Jump(_)
                | Action::Arrow(..)
                | Action::ScrollPage(..)
                | Action::Home
                | Action::Fit(_) => {}
            }
        }
        actions
    }

    fn matching(table: fn(Action) -> bool) -> Vec<Action> {
        every_action().into_iter().filter(|action| table(*action)).collect()
    }

    #[test]
    fn actions_that_run_while_busy() {
        assert_eq!(
            matching(runs_while_busy),
            [Action::ToggleFullscreen, Action::Cancel, Action::Confirm, Action::ToggleArtTitle]
        );
    }

    #[test]
    fn actions_that_run_while_loading() {
        assert_eq!(
            matching(runs_while_loading),
            [
                Action::Open,
                Action::Reload,
                Action::ToggleFullscreen,
                Action::Help,
                Action::Cancel,
                Action::Confirm,
                Action::ToggleArtTitle,
                Action::FirstImage,
                Action::LastImage,
                Action::PreviousImage,
                Action::NextImage,
                Action::SkipForward,
                Action::SkipBack,
                Action::Jump(3),
                Action::Arrow(Key::ArrowLeft, Modifiers::SHIFT),
                Action::ScrollPage(1, Modifiers::NONE),
                Action::Home,
                Action::Fit(2),
            ]
        );
    }

    #[test]
    fn actions_that_do_not_repeat_while_the_key_is_held() {
        assert_eq!(
            matching(|action| !repeats(action)),
            [
                Action::RotateViewRight,
                Action::RotateViewLeft,
                Action::ExportJxl,
                Action::PauseSlideshow,
                Action::ToggleZoomAlignment,
                Action::Confirm,
                Action::ToggleArtTitle,
            ]
        );
    }
}
