//! Keyboard shortcuts and pointer input of the paint tools.

use crate::{
    app::{
        actions::{FITS, RATIOS},
        dialogs::{Dialog, Rename, Resize},
        messages::Message,
        App,
    },
    backend::Format,
    effects,
    model::{self, Fit},
    paint, remove,
    shortcuts::{self, Action},
    text_layer, view_rotation,
};
use eframe::egui::{self, Color32, Key, Pos2, Rect, Stroke, Vec2};
use image::RgbaImage;
use std::{
    ops::ControlFlow,
    sync::{atomic::Ordering, Arc},
    time::Instant,
};

impl App {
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
            Action::PreviousImage => self.navigate(-1),
            Action::NextImage => self.navigate(1),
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
            self.toast("Cancelando após a imagem atual");
            return;
        }
        if self.edits.selection.take().is_some() {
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
        self.feedback.dialog =
            Some(Dialog::Resize(Resize { width: w.to_string(), height: h.to_string(), locked: true }));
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
                self.fail(e.to_string());
            }
        }
    }
    fn random_image(&mut self) {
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
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        shown: Rect,
        source_shown: Rect,
        sx: f32,
        sy: f32,
    ) {
        if self.background.busy
            || self.document.loading.is_some()
            || self.feedback.dialog.is_some()
            || self.feedback.error.is_some()
        {
            return;
        }
        if self.edits.editor.tool == paint::Tool::Hand {
            if response.hovered() || response.dragged_by(egui::PointerButton::Primary) {
                ctx.set_cursor_icon(if response.dragged_by(egui::PointerButton::Primary) {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            }
            return;
        }
        let Some(im) = self.document.image.clone() else {
            return;
        };
        let (scale_x, scale_y) = if self.view.rotation.swapped() { (sy, sx) } else { (sx, sy) };
        let unfocused = ctx.input(|i| i.viewport().focused == Some(false));
        let fallback = self.edits.editor.last.map(|p| {
            self.view
                .rotation
                .point(source_shown.min + Vec2::new(p[0] * scale_x, p[1] * scale_y), shown.center())
        });
        let pointer = ctx.input(|i| i.pointer.interact_pos()).or(fallback);
        let pressed = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
        let released = unfocused || ctx.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
        let hovered = response.hovered() && pointer.is_some_and(|p| shown.contains(p));
        if self.edits.editor.adjust_brush(ctx, ui, hovered, sx.abs().max(0.001), sy.abs().max(0.001)) {
            return;
        }
        if hovered {
            if let Some(p) = pointer {
                if !(self.edits.editor.start.is_some()
                    && self.edits.editor.tool == paint::Tool::Brush
                    && ctx.input(|i| i.modifiers.shift))
                {
                    self.edits.editor.cursor(ui.painter(), p, sx, sy);
                }
            }
            if matches!(
                self.edits.editor.tool,
                paint::Tool::Brush | paint::Tool::Heal | paint::Tool::Remove | paint::Tool::Clone
            ) {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            } else {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
        let frame = PaintFrame {
            shown,
            source_shown,
            rotation: self.view.rotation,
            size: im.dimensions(),
            sx,
            sy,
            scale_x,
            scale_y,
            pointer,
            pressed,
            released,
            hovered,
        };
        if self.edits.editor.tool == paint::Tool::Text {
            self.text_input(ctx, ui, response, &im, &frame);
            return;
        }
        if self.edits.editor.tool == paint::Tool::Select {
            self.select_input(ctx, ui, response, &im, &frame);
            return;
        }
        if self.edits.editor.tool == paint::Tool::Clone {
            self.draw_clone_origin(ui, &im, &frame);
        }
        if pressed && hovered && self.begin_gesture(ctx, &im, &frame).is_break() {
            return;
        }
        self.drag_gesture(ctx, ui, im, &frame);
    }
    /// Text tool: places a new text layer on press and lets the floating layer handle input.
    fn text_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        im: &Arc<RgbaImage>,
        frame: &PaintFrame,
    ) {
        let PaintFrame { shown, source_shown, scale_x, scale_y, pointer, pressed, hovered, .. } = *frame;
        let source_point = |p: Pos2| frame.source_point(p);
        if self.edits.editor.text.is_none() && pressed && hovered {
            let p = source_point(pointer.unwrap());
            let mut text = text_layer::TextLayer::new(im, self.edits.editor.color);
            text.position = [p[0].round() as i32, p[1].round() as i32];
            self.edits.editor.text = Some(text);
            self.slideshow.active = false;
            self.animation.paused = true;
            ctx.request_repaint();
        }
        if self
            .edits
            .editor
            .text
            .as_ref()
            .is_some_and(|text| !text.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, im)))
        {
            self.edits.editor.text = None;
        }
        if let Some(text) = &mut self.edits.editor.text {
            text.canvas(
                ctx,
                ui,
                response,
                source_shown,
                shown,
                Vec2::new(scale_x, scale_y),
                self.view.rotation,
                im.dimensions(),
            );
        }
    }
    /// Select tool: the editor handles the floating selection and its preview.
    fn select_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        im: &Arc<RgbaImage>,
        frame: &PaintFrame,
    ) {
        let PaintFrame { shown, source_shown, scale_x, scale_y, pressed, hovered, .. } = *frame;
        self.edits.selection = None;
        if pressed && hovered {
            self.slideshow.active = false;
            self.animation.paused = true;
        }
        self.edits.editor.selection_input(
            ctx,
            ui,
            response,
            im,
            shown,
            source_shown,
            Vec2::new(scale_x, scale_y),
            self.view.rotation,
            &self.checker_texture,
            Color32::from_rgb(
                self.settings.screen_color[0],
                self.settings.screen_color[1],
                self.settings.screen_color[2],
            ),
            self.settings.checkerboard,
        );
    }
    /// Clone tool: forgets an origin taken from another image and draws the origin marker.
    fn draw_clone_origin(&mut self, ui: &egui::Ui, im: &Arc<RgbaImage>, frame: &PaintFrame) {
        let PaintFrame { shown, source_shown, scale_x, scale_y, .. } = *frame;
        if !self
            .edits
            .editor
            .clone_image
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|source| Arc::ptr_eq(&source, im))
        {
            self.edits.editor.clone_origin = None;
            self.edits.editor.clone_image = None;
        }
        if let Some(origin) = self.edits.editor.clone_origin {
            let source = if self.edits.editor.start.is_some() {
                let last = self.edits.editor.last.unwrap_or(origin);
                let offset = self.edits.editor.clone_offset.unwrap_or([0.0; 2]);
                [last[0] + offset[0], last[1] + offset[1]]
            } else {
                origin
            };
            let pos = self.view.rotation.point(
                source_shown.min + Vec2::new(source[0] * scale_x, source[1] * scale_y),
                shown.center(),
            );
            for (width, color) in [(3.0_f32, Color32::BLACK), (1.0_f32, Color32::WHITE)] {
                let stroke = Stroke::new(width, color);
                ui.painter().line_segment([pos - Vec2::new(6.0, 0.0), pos + Vec2::new(6.0, 0.0)], stroke);
                ui.painter().line_segment([pos - Vec2::new(0.0, 6.0), pos + Vec2::new(0.0, 6.0)], stroke);
            }
        }
    }
    /// Starts a gesture at the press position. Breaks when the press was fully handled (eyedropper,
    /// clone origin, or a clone press without an origin) and no gesture continues this frame.
    fn begin_gesture(
        &mut self,
        ctx: &egui::Context,
        im: &Arc<RgbaImage>,
        frame: &PaintFrame,
    ) -> ControlFlow<()> {
        let PaintFrame { pointer, .. } = *frame;
        let source_point = |p: Pos2| frame.source_point(p);
        let origin = ctx
            .input(|i| {
                i.events
                    .iter()
                    .find_map(|event| match event {
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        } => Some(*pos),
                        _ => None,
                    })
                    .or_else(|| i.pointer.press_origin())
            })
            .unwrap_or(pointer.unwrap());
        let point = source_point(origin);
        if self.edits.editor.tool == paint::Tool::Eyedropper {
            self.edits.editor.color = paint::sample(im, point);
            return ControlFlow::Break(());
        }
        if self.edits.editor.tool == paint::Tool::Clone {
            if ctx.input(|i| i.modifiers.alt) {
                self.edits.editor.clone_origin = Some(point);
                self.edits.editor.clone_image = Some(Arc::downgrade(im));
                return ControlFlow::Break(());
            }
            if !self
                .edits
                .editor
                .clone_image
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .is_some_and(|source| Arc::ptr_eq(&source, im))
            {
                self.edits.editor.clone_origin = None;
            }
            let Some(source) = self.edits.editor.clone_origin else {
                self.toast("Alt+clique define a origem do carimbo.");
                return ControlFlow::Break(());
            };
            self.edits.editor.clone_offset = Some([source[0] - point[0], source[1] - point[1]]);
        }
        self.edits.selection = None;
        self.edits.drag_start = None;
        self.slideshow.active = false;
        self.animation.paused = true;
        self.edits.editor.start = Some(point);
        self.edits.editor.last = Some(point);
        self.edits.editor.path = vec![point];
        if matches!(self.edits.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
            self.edits.editor.begin_brush(ctx, im);
            self.edits.editor.stroke(im, point, point);
        }
        ControlFlow::Continue(())
    }
    /// Continues the gesture in progress: constrains the point, paints or previews, and finishes on release.
    fn drag_gesture(&mut self, ctx: &egui::Context, ui: &egui::Ui, im: Arc<RgbaImage>, frame: &PaintFrame) {
        let PaintFrame { shown, source_shown, sx, sy, scale_x, scale_y, pointer, released, .. } = *frame;
        let source_point = |p: Pos2| frame.source_point(p);
        if let (Some(start), Some(p)) = (self.edits.editor.start, pointer) {
            let shift = ctx.input(|i| i.modifiers.shift);
            let mut screen_point = p;
            if shift && matches!(self.edits.editor.tool, paint::Tool::Arrow | paint::Tool::Line) {
                let a = self.view.rotation.point(
                    source_shown.min + Vec2::new(start[0] * scale_x, start[1] * scale_y),
                    shown.center(),
                );
                let snapped = paint::constrain([a.x, a.y], [p.x, p.y], true);
                screen_point = Pos2::new(snapped[0], snapped[1]);
            }
            if shift && self.edits.editor.tool == paint::Tool::Brush {
                let anchor = *self.edits.editor.constraint_anchor.get_or_insert_with(|| {
                    let last = self.edits.editor.last.unwrap_or(start);
                    let a = self.view.rotation.point(
                        source_shown.min + Vec2::new(last[0] * scale_x, last[1] * scale_y),
                        shown.center(),
                    );
                    [a.x, a.y]
                });
                let dx = p.x - anchor[0];
                let dy = p.y - anchor[1];
                if self.edits.editor.constraint_axis.is_none() && dx.abs().max(dy.abs()) > 1.0 {
                    self.edits.editor.constraint_axis = Some(dx.abs() >= dy.abs());
                }
                screen_point = if self.edits.editor.constraint_axis.unwrap_or(true) {
                    Pos2::new(p.x, anchor[1])
                } else {
                    Pos2::new(anchor[0], p.y)
                };
            } else {
                self.edits.editor.constraint_anchor = None;
                self.edits.editor.constraint_axis = None;
            }
            let mut point = source_point(screen_point);
            if ctx.input(|i| i.modifiers.shift)
                && matches!(self.edits.editor.tool, paint::Tool::Rectangle | paint::Tool::Ellipse)
            {
                let dx = point[0] - start[0];
                let dy = point[1] - start[1];
                let side = dx.abs().min(dy.abs());
                point = [start[0] + side * dx.signum(), start[1] + side * dy.signum()];
            }
            if shift && self.edits.editor.tool == paint::Tool::Brush {
                let cursor = self.view.rotation.point(
                    source_shown.min + Vec2::new(point[0] * scale_x, point[1] * scale_y),
                    shown.center(),
                );
                self.edits.editor.cursor(ui.painter(), cursor, sx, sy);
            }
            if let Some(last) = self.edits.editor.last {
                if point != last {
                    if matches!(self.edits.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
                        self.edits.editor.stroke(&im, last, point);
                    }
                    if matches!(self.edits.editor.tool, paint::Tool::Heal | paint::Tool::Remove) {
                        self.edits.editor.path.push(point);
                    }
                }
            }
            self.edits.editor.last = Some(point);
            if matches!(self.edits.editor.tool, paint::Tool::Rectangle | paint::Tool::Ellipse) {
                let a = source_shown.min + Vec2::new(start[0] * scale_x, start[1] * scale_y);
                let b = source_shown.min + Vec2::new(point[0] * scale_x, point[1] * scale_y);
                let bounds = self.view.rotation.rect(Rect::from_two_pos(a, b), shown.center());
                self.edits.editor.shape_preview(ui.painter(), bounds, (scale_x * scale_y).sqrt());
            }
            if matches!(self.edits.editor.tool, paint::Tool::Heal | paint::Tool::Remove) {
                self.edits.editor.heal_preview.paint(
                    ctx,
                    ui.painter(),
                    &self.edits.editor.path,
                    self.edits.editor.diameter,
                    im.dimensions(),
                    source_shown,
                    shown,
                    Vec2::new(scale_x, scale_y),
                    self.view.rotation,
                );
            }
            if matches!(self.edits.editor.tool, paint::Tool::Arrow | paint::Tool::Line) {
                let segments = if self.edits.editor.tool == paint::Tool::Line {
                    vec![[start, point]]
                } else {
                    paint::arrow_segments(start, point, self.edits.editor.diameter)
                };
                for [a, b] in segments {
                    let a = self
                        .view
                        .rotation
                        .point(source_shown.min + Vec2::new(a[0] * scale_x, a[1] * scale_y), shown.center());
                    let b = self
                        .view
                        .rotation
                        .point(source_shown.min + Vec2::new(b[0] * scale_x, b[1] * scale_y), shown.center());
                    ui.painter().line_segment(
                        [a, b],
                        Stroke::new(
                            self.edits.editor.diameter * (scale_x * scale_y).sqrt(),
                            Color32::from_rgb(
                                self.edits.editor.color[0],
                                self.edits.editor.color[1],
                                self.edits.editor.color[2],
                            ),
                        ),
                    );
                }
            }
            ctx.request_repaint();
            if released {
                self.finish_gesture(ctx, im, start, point);
            }
        }
    }
    /// Commits a brush or clone stroke, or renders the other tools off the UI thread.
    fn finish_gesture(&mut self, ctx: &egui::Context, im: Arc<RgbaImage>, start: [f32; 2], point: [f32; 2]) {
        if matches!(self.edits.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
            if let Some(pixels) = self.edits.editor.pixels.take() {
                self.commit_paint(ctx, pixels);
            }
            if self.edits.editor.tool == paint::Tool::Clone {
                self.edits.editor.clone_image = self.document.image.as_ref().map(Arc::downgrade);
            }
        } else {
            let tool = self.edits.editor.tool;
            let diameter = self.edits.editor.diameter;
            let color = self.edits.editor.color;
            let fill = self.edits.editor.filled.then_some(self.edits.editor.fill_color);
            let tolerance = self.edits.editor.tolerance;
            let path = std::mem::take(&mut self.edits.editor.path);
            self.background.busy = true;
            self.background.jobs.spawn(move || {
                let mut pixels = (*im).clone();
                let mut result = Ok(());
                match tool {
                    paint::Tool::Line => {
                        paint::brush(&mut pixels, start, point, diameter, 1.0, color);
                    }
                    paint::Tool::Arrow => paint::arrow(&mut pixels, start, point, diameter, color),
                    paint::Tool::Bucket => paint::fill(&mut pixels, start, color, tolerance),
                    paint::Tool::Heal => {
                        result = paint::heal(&mut pixels, &path, diameter);
                    }
                    paint::Tool::Remove => {
                        result = remove::apply(&mut pixels, &path, diameter);
                    }
                    paint::Tool::Rectangle | paint::Tool::Ellipse => paint::shape(
                        &mut pixels,
                        start,
                        point,
                        diameter,
                        color,
                        tool == paint::Tool::Ellipse,
                        fill,
                    ),
                    _ => {}
                }
                Message::Painted(im, result.map(|_| pixels))
            });
        }
        self.edits.editor.reset_gesture();
    }
}

/// Geometry and pointer state of one frame of paint input.
#[derive(Clone, Copy)]
struct PaintFrame {
    /// The rotated image on screen.
    shown: Rect,
    /// The unrotated image rectangle that the view rotation maps onto `shown`.
    source_shown: Rect,
    rotation: view_rotation::Rotation,
    /// Source image size in pixels.
    size: (u32, u32),
    sx: f32,
    sy: f32,
    /// Screen points per source pixel along the source axes.
    scale_x: f32,
    scale_y: f32,
    pointer: Option<Pos2>,
    pressed: bool,
    released: bool,
    hovered: bool,
}

impl PaintFrame {
    /// The source pixel position under the screen position `p`, clamped to the image.
    fn source_point(&self, p: Pos2) -> [f32; 2] {
        let p = self.rotation.inverse().point(p, self.shown.center());
        [
            ((p.x - self.source_shown.left()) / self.scale_x).clamp(0.0, self.size.0 as f32 - 0.001),
            ((p.y - self.source_shown.top()) / self.scale_y).clamp(0.0, self.size.1 as f32 - 0.001),
        ]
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
