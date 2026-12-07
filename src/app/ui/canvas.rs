//! The central canvas: the image, the crop selection, paint input and overlays.

use crate::{
    app::{
        actions::FITS,
        dialogs::{Dialog, GoTo},
        ui::widgets::item,
        App,
    },
    i18n::{self, t},
    model::{self, Crop, Fit},
    paint,
    shortcuts::{self, Action},
    tiles::TilePlacement,
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use image::RgbaImage;
use std::{sync::Arc, time::Duration};

impl App {
    pub(crate) fn canvas(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(
                self.settings.screen_color[0],
                self.settings.screen_color[1],
                self.settings.screen_color[2],
            )))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                self.view.canvas = rect;
                let response = ui.allocate_rect(
                    rect,
                    if self.document.loading.is_none() { Sense::click_and_drag() } else { Sense::hover() },
                );
                let display_image = self.document.image.clone();
                let display_texture = self.document.texture.clone();
                if let (Some(im), Some(texture)) = (&display_image, &display_texture) {
                    self.canvas_image(ctx, ui, &response, rect, im, texture);
                } else if !self.background.busy
                    && self.document.loading.is_none()
                    && self.feedback.error.is_none()
                    && self.feedback.dialog.is_none()
                {
                    self.welcome(ctx);
                }
                if self.chrome.fullscreen && self.settings.show_art_title {
                    self.fullscreen_title(ui, rect);
                }
                self.slide_extras(ui, rect);
                self.zoom_notice(ctx);
                self.progress_text(ui, rect);
            });
    }
    /// Draws the image and handles the crop selection, paint input, wheel, double click and context menu.
    fn canvas_image(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        response: &egui::Response,
        rect: Rect,
        im: &Arc<RgbaImage>,
        texture: &egui::TextureHandle,
    ) {
        let editing = self.edits.editor.enabled
            && !self.chrome.fullscreen
            && self.edits.editor.tool != paint::Tool::Crop;
        let source_dimensions = im.dimensions();
        let layout = self.place_image(ctx, response, rect, editing, source_dimensions);
        self.draw_checkerboard(ui, &layout);
        self.draw_image(ctx, ui, im, texture, source_dimensions, &layout);
        self.draw_fixed_grid(ui, &layout);
        if self.edits.straighten && !editing {
            self.straighten_input(ui, response);
            return;
        }
        self.crop_selection_input(ctx, ui, response, editing, source_dimensions, &layout);
        if self.edits.selection.is_some() {
            self.edits.last_selection = self.edits.selection;
        }
        if editing {
            self.paint_input(ctx, ui, response, &layout);
        }
        self.canvas_wheel(ctx, response, layout.pan_limit);
        if !editing && response.double_clicked() {
            self.toggle_fullscreen(ctx);
        }
        if !(editing && (self.edits.editor.suppress_context || ctx.input(|i| i.modifiers.alt))) {
            response.context_menu(|ui| {
                self.canvas_context_menu(ctx, ui, editing);
            });
        }
    }
    /// Lays out the image on the canvas `rect`: zoom, initial alignment, Hand tool drag and clamped pan.
    fn place_image(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        rect: Rect,
        editing: bool,
        source_dimensions: (u32, u32),
    ) -> ImageLayout {
        let (w, h) = self.view.rotation.dimensions(source_dimensions);
        let (sx, sy) = model::display_scale(
            self.view.fit,
            (w, h),
            (rect.width(), rect.height()),
            self.view.zoom,
            self.view.pixel_ratio,
        );
        let size = Vec2::new(w as f32 * sx, h as f32 * sy);
        let limit =
            Vec2::new(((size.x - rect.width()) / 2.0).max(0.0), ((size.y - rect.height()) / 2.0).max(0.0));
        if self.view.align {
            let (x, y) = model::initial_pan(
                (size.x, size.y),
                (rect.width(), rect.height()),
                self.settings.zoom_top_left,
                self.view.fit,
            );
            self.view.pan = Vec2::new(x, y);
            self.view.align = false;
        }
        if editing
            && self.edits.editor.tool == paint::Tool::Hand
            && !self.background.busy
            && self.document.loading.is_none()
            && self.feedback.dialog.is_none()
            && self.feedback.error.is_none()
            && response.dragged_by(egui::PointerButton::Primary)
        {
            self.view.pan += ctx.input(|i| i.pointer.delta());
        }
        self.view.pan.x = self.view.pan.x.clamp(-limit.x, limit.x);
        self.view.pan.y = self.view.pan.y.clamp(-limit.y, limit.y);
        let shown = Rect::from_center_size(rect.center() + self.view.pan, size);
        let shown = Rect::from_min_size(
            Pos2::new(
                (shown.min.x * ctx.pixels_per_point()).round() / ctx.pixels_per_point(),
                (shown.min.y * ctx.pixels_per_point()).round() / ctx.pixels_per_point(),
            ),
            shown.size(),
        );
        self.view.shown = shown;
        let source_shown = if self.view.rotation.swapped() {
            Rect::from_center_size(shown.center(), Vec2::new(size.y, size.x))
        } else {
            shown
        };
        ImageLayout { rect, shown, source_shown, w, h, sx, sy, pan_limit: limit }
    }
    /// Paints the checkerboard behind a transparent image when the setting is on.
    fn draw_checkerboard(&self, ui: &egui::Ui, layout: &ImageLayout) {
        let ImageLayout { shown, w, h, sx, sy, .. } = *layout;
        let size = Vec2::new(w as f32 * sx, h as f32 * sy);
        if self.settings.checkerboard && self.document.has_alpha {
            ui.painter().image(
                self.checker_texture.id(),
                shown,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(size.x / 32.0, size.y / 32.0)),
                Color32::WHITE,
            );
        }
    }
    /// Crop selection input outside paint mode: a click outside the selection clears it, a drag starts,
    /// moves or resizes it, and the result is stored in source image coordinates.
    fn crop_selection_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        editing: bool,
        source_dimensions: (u32, u32),
        layout: &ImageLayout,
    ) {
        let ImageLayout { shown, w, h, .. } = *layout;
        let mut view_selection = self.edits.selection.map(|c| self.view.rotation.crop(c, source_dimensions));
        let mut view_ratio = self.edits.ratio.map(|r| if self.view.rotation.swapped() { 1.0 / r } else { r });
        if !editing && response.clicked_by(egui::PointerButton::Primary) {
            if let (Some(crop), Some(pointer)) = (view_selection, response.interact_pointer_pos()) {
                let selection_rect = layout.screen_rect(crop);
                // Keep the resize handles clickable just outside the border.
                if !selection_rect.expand(10.0).contains(pointer) {
                    view_selection = None;
                    self.edits.lossless = false;
                    self.edits.drag_start = None;
                }
            }
        }
        let free_selection_started =
            self.start_free_selection(ctx, response, editing, layout, &mut view_selection, &mut view_ratio);
        let previous = self.edits.selection;
        if !editing {
            let drawn = self.lasso_input(ctx, response, layout, &mut view_selection);
            if let Some(c) = view_selection {
                let sel = layout.screen_rect(c);
                if self.edits.lasso.is_empty() {
                    self.draw_selection(ui, shown, sel, c);
                } else {
                    self.draw_lasso(ui, layout);
                }
                self.begin_selection_drag(response, sel, c, free_selection_started);
                if let Some(c) = self.drag_selection(ctx, response, layout, view_ratio) {
                    view_selection = Some(c);
                }
            } else if response.dragged() {
                self.view.pan += ctx.input(|i| i.pointer.delta());
            }
            let moving = self.edits.drag_start.is_some();
            if response.drag_stopped() {
                self.edits.drag_start = None;
            }
            self.edits.selection =
                view_selection.map(|c| self.view.rotation.inverse().crop(c.bounded(w, h), (w, h)));
            self.edits.ratio = view_ratio.map(|r| if self.view.rotation.swapped() { 1.0 / r } else { r });
            self.align_selection();
            if let (Some(points), Some(crop)) = (drawn, self.edits.selection) {
                let to_source = self.view.rotation.inverse();
                self.edits.outline = Some((crop, points.into_iter().map(|p| to_source.unit(p)).collect()));
            } else if let (true, Some((owner, _)), Some(now)) =
                (moving, self.edits.outline.as_mut(), self.edits.selection)
            {
                // The outline follows its selection while it is moved or resized.
                if Some(*owner) == previous {
                    *owner = now;
                }
            }
        }
    }
    /// Extends the freehand outline being drawn and keeps the selection on its bounding
    /// rectangle. When the drag ends, returns the outline as fractions of that rectangle, or
    /// clears the selection if the outline is too small.
    fn lasso_input(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        layout: &ImageLayout,
        view_selection: &mut Option<Crop>,
    ) -> Option<Vec<[f32; 2]>> {
        let last = *self.edits.lasso.last()?;
        if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
            let point = layout.view_point(p);
            if ((point[0] - last[0]) * layout.sx).hypot((point[1] - last[1]) * layout.sy) >= 2.0 {
                self.edits.lasso.push(point);
            }
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0.0f32, 0.0f32);
        for &[x, y] in &self.edits.lasso {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let (left, top) = (x0.floor() as u32, y0.floor() as u32);
        let crop = Crop {
            x: left,
            y: top,
            w: (x1.ceil() as u32).saturating_sub(left).max(1),
            h: (y1.ceil() as u32).saturating_sub(top).max(1),
        }
        .bounded(layout.w, layout.h);
        *view_selection = Some(crop);
        if !response.drag_stopped() && ctx.input(|i| i.pointer.primary_down()) {
            return None;
        }
        let lasso = std::mem::take(&mut self.edits.lasso);
        if lasso.len() < 3 || crop.w < 2 || crop.h < 2 {
            *view_selection = None;
            return None;
        }
        let (fx, fy, fw, fh) = (crop.x as f32, crop.y as f32, crop.w as f32, crop.h as f32);
        Some(lasso.into_iter().map(|[x, y]| [(x - fx) / fw, (y - fy) / fh]).collect())
    }
    /// The freehand outline being drawn.
    fn draw_lasso(&self, ui: &egui::Ui, layout: &ImageLayout) {
        let points: Vec<Pos2> = self
            .edits
            .lasso
            .iter()
            .map(|&[x, y]| layout.shown.min + Vec2::new(x * layout.sx, y * layout.sy))
            .collect();
        ui.painter()
            .add(egui::Shape::line(points.clone(), Stroke::new(3.0_f32, Color32::from_black_alpha(150))));
        ui.painter().add(egui::Shape::line(points, Stroke::new(1.5_f32, Color32::WHITE)));
    }
    /// Paints the image, through original-resolution tiles when the preview texture is too coarse.
    fn draw_image(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        im: &Arc<RgbaImage>,
        texture: &egui::TextureHandle,
        source_dimensions: (u32, u32),
        layout: &ImageLayout,
    ) {
        let ImageLayout { rect, shown, source_shown, sx, sy, .. } = *layout;
        let preview_scale = texture.size()[0] as f32 / source_dimensions.0 as f32;
        let settled =
            self.document.loading.is_none() && self.last_navigation.elapsed() >= Duration::from_millis(150);
        if self.last_navigation.elapsed() < Duration::from_millis(150) {
            crate::app::repaint_when_due(
                ctx,
                Duration::from_millis(150).saturating_sub(self.last_navigation.elapsed()),
            );
        }
        if self.edits.editor.texture.is_none()
            && self.document.loading.is_none()
            && needs_tiles(
                self.view.fit,
                settled,
                (sx * ctx.pixels_per_point(), sy * ctx.pixels_per_point()),
                (preview_scale, texture.size()[1] as f32 / source_dimensions.1 as f32),
            )
        {
            self.tiles.draw(
                ctx,
                ui.painter(),
                im.clone(),
                texture.id(),
                &TilePlacement { shown: source_shown, view: rect, rotation: self.view.rotation },
            );
        } else {
            self.view.rotation.paint(
                ui.painter(),
                self.edits.editor.texture.as_ref().unwrap_or(texture).id(),
                source_shown,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                shown.center(),
            );
        }
    }
    /// Starts a new free selection when a drag begins on the image outside the current selection.
    /// Returns whether it started.
    fn start_free_selection(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        editing: bool,
        layout: &ImageLayout,
        view_selection: &mut Option<Crop>,
        view_ratio: &mut Option<f32>,
    ) -> bool {
        let ImageLayout { shown, .. } = *layout;
        let mut free_selection_started = false;
        if !editing
            && !self.chrome.fullscreen
            && !self.background.busy
            && self.document.loading.is_none()
            && matches!(self.view.fit, Fit::Large | Fit::All)
            && response.drag_started_by(egui::PointerButton::Primary)
        {
            if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
                let touches_selection =
                    view_selection.is_some_and(|crop| layout.screen_rect(crop).expand(14.0).contains(origin));
                if shown.contains(origin) && !touches_selection {
                    let (x, y) = layout.pixel_at(origin);
                    let crop = Crop { x, y, w: 1, h: 1 };
                    if !(self.edits.editor.enabled && self.edits.editor.tool == paint::Tool::Crop) {
                        *view_ratio = None;
                    }
                    self.edits.lossless = false;
                    self.edits.outline = None;
                    *view_selection = Some(crop);
                    if self.settings.selection_shape == crate::selection::Shape::Freehand {
                        self.edits.lasso = vec![layout.view_point(origin)];
                    } else {
                        self.edits.drag_start = Some((origin, crop, 0));
                    }
                    free_selection_started = true;
                }
            }
        }
        free_selection_started
    }
    /// Darkens the image outside the selection and draws its border, thirds, handles and size.
    fn draw_selection(&self, ui: &egui::Ui, shown: Rect, sel: Rect, c: Crop) {
        let dark = Color32::from_black_alpha(145);
        let shaped = !self.edits.lossless;
        let ellipse = shaped && self.settings.selection_shape == crate::selection::Shape::Ellipse;
        let outline: Option<Vec<Pos2>> = self
            .edits
            .outline
            .as_ref()
            .filter(|(owner, _)| {
                shaped
                    && self.settings.selection_shape == crate::selection::Shape::Freehand
                    && Some(*owner) == self.edits.selection
            })
            .map(|(_, points)| {
                points
                    .iter()
                    .map(|&p| {
                        let [u, v] = self.view.rotation.unit(p);
                        sel.min + Vec2::new(u * sel.width(), v * sel.height())
                    })
                    .collect()
            });
        if outline.is_some() && self.edits.inverted {
            // The outline alone marks a freehand selection whose inside stays untouched.
        } else if shaped && self.edits.inverted {
            // The inside is what stays untouched: dim it instead of the surroundings.
            if ellipse {
                ui.painter().add(egui::Shape::ellipse_filled(sel.center(), sel.size() / 2.0, dark));
            } else {
                ui.painter().rect_filled(sel, 0.0, dark);
            }
        } else {
            for r in [
                Rect::from_min_max(shown.min, Pos2::new(shown.max.x, sel.min.y)),
                Rect::from_min_max(Pos2::new(shown.min.x, sel.max.y), shown.max),
                Rect::from_min_max(Pos2::new(shown.min.x, sel.min.y), Pos2::new(sel.min.x, sel.max.y)),
                Rect::from_min_max(Pos2::new(sel.max.x, sel.min.y), Pos2::new(shown.max.x, sel.max.y)),
            ] {
                ui.painter().rect_filled(r, 0.0, dark);
            }
        }
        ui.painter().rect_stroke(sel, 0.0, Stroke::new(1.0_f32, Color32::WHITE), egui::StrokeKind::Inside);
        if let Some(points) = outline {
            for stroke in
                [Stroke::new(3.0_f32, Color32::from_black_alpha(150)), Stroke::new(1.5_f32, Color32::WHITE)]
            {
                ui.painter().add(egui::Shape::closed_line(points.clone(), stroke));
            }
        }
        if ellipse {
            let radius = sel.size() / 2.0;
            ui.painter().add(egui::Shape::ellipse_stroke(
                sel.center(),
                radius,
                Stroke::new(3.0_f32, Color32::from_black_alpha(150)),
            ));
            ui.painter().add(egui::Shape::ellipse_stroke(
                sel.center(),
                radius,
                Stroke::new(1.5_f32, Color32::WHITE),
            ));
        }
        for &fraction in self.settings.selection_grid.fractions() {
            let x = sel.left() + sel.width() * fraction;
            let y = sel.top() + sel.height() * fraction;
            for line in [
                [Pos2::new(x, sel.top()), Pos2::new(x, sel.bottom())],
                [Pos2::new(sel.left(), y), Pos2::new(sel.right(), y)],
            ] {
                ui.painter().line_segment(line, Stroke::new(2.0_f32, Color32::from_black_alpha(120)));
                ui.painter().line_segment(line, Stroke::new(1.0_f32, Color32::from_white_alpha(180)));
            }
        }
        let handle = (sel.width().min(sel.height()) * 0.12).clamp(8.0, 24.0);
        for (pos, dx, dy) in [
            (sel.left_top(), 1.0, 1.0),
            (sel.right_top(), -1.0, 1.0),
            (sel.left_bottom(), 1.0, -1.0),
            (sel.right_bottom(), -1.0, -1.0),
        ] {
            let points = vec![pos + Vec2::new(dx * handle, 0.0), pos, pos + Vec2::new(0.0, dy * handle)];
            ui.painter()
                .add(egui::Shape::line(points.clone(), Stroke::new(7.0_f32, Color32::from_black_alpha(150))));
            ui.painter().add(egui::Shape::line(points, Stroke::new(5.0_f32, Color32::WHITE)));
        }
        for (pos, horizontal) in [
            (sel.center_top(), true),
            (sel.center_bottom(), true),
            (sel.left_center(), false),
            (sel.right_center(), false),
        ] {
            let d = if horizontal { Vec2::new(handle, 0.0) } else { Vec2::new(0.0, handle) };
            ui.painter()
                .line_segment([pos - d, pos + d], Stroke::new(7.0_f32, Color32::from_black_alpha(150)));
            ui.painter().line_segment([pos - d, pos + d], Stroke::new(5.0_f32, Color32::WHITE));
        }
        let actual = c.w as f32 / c.h as f32;
        let label = format!(
            "{} × {}{}",
            c.w,
            c.h,
            if self.edits.lossless {
                format!(" · lossless JPEG · aspect ratio {actual:.4}")
            } else {
                String::new()
            }
        );
        let label = t(&label);
        let pos = sel.min + Vec2::new(6.0, 6.0);
        let font = egui::FontId::monospace(14.0);
        for offset in [Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0)] {
            ui.painter().text(pos + offset, egui::Align2::LEFT_TOP, &label, font.clone(), Color32::BLACK);
        }
        ui.painter().text(pos, egui::Align2::LEFT_TOP, label, font, Color32::WHITE);
    }
    /// Straighten mode: a drag draws the line to level; releasing it opens Fine rotation.
    fn straighten_input(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.edits.straighten_from = ui.ctx().input(|i| i.pointer.press_origin());
        }
        let (Some(a), Some(b)) = (self.edits.straighten_from, ui.ctx().input(|i| i.pointer.latest_pos()))
        else {
            return;
        };
        for (width, color) in
            [(4.0_f32, Color32::from_black_alpha(160)), (2.0, Color32::from_rgb(255, 210, 0))]
        {
            ui.painter().line_segment([a, b], Stroke::new(width, color));
        }
        if response.drag_stopped() {
            self.edits.straighten_from = None;
            if a.distance(b) > 8.0 {
                self.finish_straighten((a.x, a.y), (b.x, b.y));
            }
        }
    }
    /// Lines every `settings.fixed_grid` image pixels over the image.
    fn draw_fixed_grid(&self, ui: &egui::Ui, layout: &ImageLayout) {
        let spacing = self.settings.fixed_grid;
        if spacing == 0 {
            return;
        }
        let ImageLayout { shown, sx, sy, .. } = *layout;
        let (step_x, step_y) = (spacing as f32 * sx, spacing as f32 * sy);
        if step_x < 4.0 || step_y < 4.0 {
            return;
        }
        let visible = shown.intersect(ui.clip_rect());
        let stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(110));
        let first =
            |start: f32, origin: f32, step: f32| origin + ((start - origin) / step).ceil().max(1.0) * step;
        let mut x = first(visible.left(), shown.left(), step_x);
        while x < visible.right() {
            ui.painter().vline(x, visible.y_range(), stroke);
            x += step_x;
        }
        let mut y = first(visible.top(), shown.top(), step_y);
        while y < visible.bottom() {
            ui.painter().hline(visible.x_range(), y, stroke);
            y += step_y;
        }
    }
    /// Records which corner, edge or the inside of the selection a drag starts on.
    fn begin_selection_drag(
        &mut self,
        response: &egui::Response,
        sel: Rect,
        c: Crop,
        free_selection_started: bool,
    ) {
        if response.drag_started_by(egui::PointerButton::Primary) && !free_selection_started {
            if let Some(p) = response.interact_pointer_pos() {
                self.edits.drag_start = Some((p, c, selection_drag_kind(sel, p)));
            }
        }
    }
    /// The selection moved or resized by the drag in progress, in view coordinates.
    fn drag_selection(
        &self,
        ctx: &egui::Context,
        response: &egui::Response,
        layout: &ImageLayout,
        view_ratio: Option<f32>,
    ) -> Option<Crop> {
        if response.dragged_by(egui::PointerButton::Primary) {
            if let (Some(drag), Some(p)) = (self.edits.drag_start, response.interact_pointer_pos()) {
                return Some(dragged_crop(layout, drag, p, ctx.input(|i| i.modifiers.alt), view_ratio));
            }
        }
        None
    }
    /// Applies the mouse wheel over the canvas: zoom at the pointer, pan, or navigate.
    fn canvas_wheel(&mut self, ctx: &egui::Context, response: &egui::Response, limit: Vec2) {
        if response.hovered() {
            let (scroll, modifiers) = ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers));
            if scroll != 0.0 {
                match model::wheel_action(self.view.wheel_fit, modifiers.ctrl, modifiers.alt) {
                    model::WheelAction::Zoom => {
                        if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos()) {
                            self.zoom_at_pointer(if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 }, pointer);
                        }
                    }
                    model::WheelAction::Pan => {
                        self.view.pan.y = (self.view.pan.y + scroll).clamp(-limit.y, limit.y)
                    }
                    model::WheelAction::Navigate => {
                        if !self.edits.editor.enabled {
                            self.navigate(if scroll > 0.0 { -1 } else { 1 });
                        }
                    }
                }
            }
        }
    }
    /// The canvas context menu; reduced to view commands in fullscreen.
    fn canvas_context_menu(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, editing: bool) {
        self.menu_visuals(ui);
        if self.document.loading.is_some() || self.edits.editor.pending() {
            ui.disable();
        }
        if self.chrome.fullscreen {
            if item(ui, "Exit fullscreen", "") {
                self.toggle_fullscreen(ctx);
            }
            ui.menu_button(t("Zoom mode"), |ui| {
                for (label, fit) in FITS {
                    if item(ui, label, "") {
                        self.set_fit(fit);
                    }
                }
            });
            if item(
                ui,
                if self.slideshow.active { "Stop slideshow" } else { "Start slideshow" },
                &shortcuts::label(Action::Slideshow),
            ) {
                self.toggle_slideshow();
            }
            if item(ui, "Close app", "") {
                self.close_program(ctx);
            }
            ui.separator();
            self.view_rotation_menu(ui);
            ui.add_enabled_ui(!self.document.files.is_empty(), |ui| {
                if item(ui, "Go to image", "") {
                    self.feedback.dialog = Some(Dialog::GoTo(GoTo { number: String::new(), focus: true }));
                }
            });
            return;
        }
        ui.menu_button(t("Crop"), |ui| {
            self.crop_choices(ui, false);
        });
        if self.document.jpeg.is_some() {
            ui.add_enabled_ui(!self.edits.dirty, |ui| {
                ui.menu_button(t("JPEG crop"), |ui| {
                    self.crop_choices(ui, true);
                });
            });
        }
        if !editing
            && !self.background.busy
            && self.edits.selection.is_some()
            && item(ui, "Invert aspect ratio", "")
        {
            self.invert_crop_ratio();
        }
        if item(ui, "Apply selection", &shortcuts::labels(&[Action::Confirm, Action::ApplyCrop])) {
            self.apply_crop(ctx);
        }
        if item(ui, "Copy", &shortcuts::label(Action::Copy)) {
            self.clipboard_copy();
        }
        if item(ui, "Paste as new image", &shortcuts::label(Action::Paste)) {
            self.clipboard_paste(ctx);
        }
        if item(ui, "Undo", &shortcuts::label(Action::Undo)) {
            self.undo(ctx);
        }
        if item(ui, "Insert text", &shortcuts::label(Action::InsertText)) {
            self.insert_text();
        }
        ui.separator();
        if item(ui, "Open", &shortcuts::label(Action::Open)) {
            self.choose_open();
        }
        if item(ui, "Save image", &shortcuts::label(Action::Save)) {
            self.save_original();
        }
        if item(ui, "Print", &shortcuts::label(Action::Print)) {
            self.print_image();
        }
        if item(ui, "Start slideshow", &shortcuts::label(Action::Slideshow)) {
            self.start_slideshow(None, Default::default());
        }
        ui.separator();
        self.view_rotation_menu(ui);
        ui.add_enabled_ui(!self.document.files.is_empty(), |ui| {
            if item(ui, "Go to image", "") {
                self.feedback.dialog = Some(Dialog::GoTo(GoTo { number: String::new(), focus: true }));
            }
        });
    }
    /// The welcome screen shown when no image is open.
    fn welcome(&mut self, ctx: &egui::Context) {
        egui::Area::new(egui::Id::new("welcome")).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(
            ctx,
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("LumeView").size(32.0).color(Color32::WHITE));
                    ui.label(
                        egui::RichText::new(t("Open an image or paste from the clipboard."))
                            .color(Color32::LIGHT_GRAY),
                    );
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Open image")).clicked() {
                            self.choose_open();
                        }
                        if ui.button(t("Paste as new image")).clicked() {
                            self.clipboard_paste(ctx);
                        }
                    });
                    ui.add_space(12.0);
                    let hint = if self.file_drop {
                        "Drop a file here • Ctrl+O open • Ctrl+V paste"
                    } else {
                        "Ctrl+O open • Ctrl+V paste"
                    };
                    ui.label(egui::RichText::new(t(hint)).small().color(Color32::GRAY));
                });
            },
        );
    }
    /// The file name overlay in fullscreen.
    fn fullscreen_title(&self, ui: &egui::Ui, rect: Rect) {
        let title = self.display_name();
        let [r, g, b] = self.settings.title_color;
        let color = Color32::from_rgb(r, g, b);
        let horizontal = match self.settings.title_alignment {
            1 => egui::Align::Center,
            2 => egui::Align::Max,
            _ => egui::Align::Min,
        };
        let vertical = match self.settings.title_position {
            1 => egui::Align::Center,
            2 => egui::Align::Max,
            _ => egui::Align::Min,
        };
        let anchor = egui::Align2([horizontal, vertical]);
        let pos = anchor.pos_in_rect(&rect.shrink(12.0));
        let font = egui::FontId::proportional(self.settings.title_size.clamp(10.0, 36.0));
        let galley = ui.painter().layout_no_wrap(title, font, color);
        let bounds = anchor.anchor_rect(Rect::from_min_size(pos, galley.size()));
        let alpha =
            ((100 - self.settings.title_background_transparency.min(100)) as f32 * 2.55).round() as u8;
        ui.painter().rect_filled(bounds.expand2(Vec2::new(5.0, 3.0)), 2.0, Color32::from_black_alpha(alpha));
        ui.painter().galley(bounds.min, galley, color);
    }
    /// The zoom mode notice at the top of the canvas.
    fn zoom_notice(&self, ctx: &egui::Context) {
        if let Some((label, started)) = &self.view.zoom_notice {
            if started.elapsed() < Duration::from_secs(3) {
                egui::Area::new(egui::Id::new("zoom_notice"))
                    .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 70.0))
                    .interactable(false)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::NONE
                            .fill(Color32::from_black_alpha(220))
                            .corner_radius(6.0)
                            .inner_margin(14.0)
                            .show(ui, |ui| {
                                let galley = ui.painter().layout_no_wrap(
                                    t(label),
                                    egui::FontId::proportional(24.0),
                                    Color32::WHITE,
                                );
                                let (_, bounds) = ui.allocate_space(galley.size());
                                ui.painter().galley(bounds.min, galley.clone(), Color32::WHITE);
                                ui.painter().galley(bounds.min + Vec2::new(0.5, 0.0), galley, Color32::WHITE);
                            });
                    });
                crate::app::repaint_when_due(
                    ctx,
                    Duration::from_secs(3) - started.elapsed().min(Duration::from_secs(3)),
                );
            }
        }
    }
    /// During a slideshow: the transition of a new slide and the slide text.
    fn slide_extras(&mut self, ui: &egui::Ui, rect: Rect) {
        if !self.slideshow.active {
            return;
        }
        const DURATION: Duration = Duration::from_millis(600);
        if let Some(start) = self.slideshow.faded_at {
            let elapsed = start.elapsed();
            if elapsed >= DURATION || self.document.loading.is_some() {
                if self.document.loading.is_none() {
                    self.slideshow.faded_at = None;
                }
            } else {
                let [r, g, b] = self.settings.screen_color;
                let progress = elapsed.as_secs_f32() / DURATION.as_secs_f32();
                let transition = self.slideshow.transition;
                let alpha = if transition == crate::slideshow::Transition::Fade {
                    (255.0 * (1.0 - progress)) as u8
                } else {
                    255
                };
                for covered in crate::slideshow::covered(transition, rect, progress) {
                    ui.painter().rect_filled(covered, 0.0, Color32::from_rgba_unmultiplied(r, g, b, alpha));
                }
                ui.ctx().request_repaint();
            }
        }
        let note = self
            .document
            .path
            .as_ref()
            .and_then(|p| self.slideshow.notes.get(p))
            .map(|n| n.text.clone())
            .filter(|t| !t.trim().is_empty());
        let template = note.unwrap_or_else(|| self.settings.slide_text.clone());
        if !template.trim().is_empty() && self.document.image.is_some() {
            let text = crate::text_style::expand(&template, &self.text_placeholders());
            let pos = rect.left_bottom() + Vec2::new(16.0, -40.0);
            let font = egui::FontId::proportional(20.0);
            for offset in [Vec2::new(1.5, 1.5), Vec2::new(-1.0, -1.0)] {
                ui.painter().text(
                    pos + offset,
                    egui::Align2::LEFT_BOTTOM,
                    &text,
                    font.clone(),
                    Color32::from_black_alpha(200),
                );
            }
            ui.painter().text(pos, egui::Align2::LEFT_BOTTOM, text, font, Color32::WHITE);
        }
    }
    /// The progress text while busy or loading, otherwise the latest notice.
    fn progress_text(&self, ui: &egui::Ui, rect: Rect) {
        if self.background.busy
            || self
                .document
                .loading
                .as_ref()
                .map(|(_, t)| t.elapsed() > Duration::from_millis(250))
                .unwrap_or(false)
        {
            let paused = self
                .background
                .batch_pause
                .as_ref()
                .is_some_and(|p| p.load(std::sync::atomic::Ordering::Relaxed));
            let text = self
                .background
                .batch_progress
                .map(|(n, t)| format!("Converting {n}/{t}"))
                .unwrap_or_else(|| "Processing".into());
            let text = if paused { format!("{} · {}", i18n::t(&text), i18n::t("paused")) } else { text };
            ui.painter().text(
                rect.left_bottom() + Vec2::new(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                i18n::t(&text),
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
        } else if let Some((s, t)) = &self.feedback.notice {
            if t.elapsed() < Duration::from_secs(4) {
                ui.painter().text(
                    rect.left_bottom() + Vec2::new(12.0, -12.0),
                    egui::Align2::LEFT_BOTTOM,
                    i18n::t(s),
                    egui::FontId::proportional(13.0),
                    Color32::LIGHT_GRAY,
                );
            }
        }
    }
}

/// Where the image is drawn on the canvas.
#[derive(Clone, Copy)]
pub(crate) struct ImageLayout {
    /// The canvas.
    pub(crate) rect: Rect,
    /// The rotated image on screen.
    pub(crate) shown: Rect,
    /// The unrotated image rectangle that the view rotation maps onto `shown`.
    pub(crate) source_shown: Rect,
    /// Image size in pixels after the view rotation.
    pub(crate) w: u32,
    pub(crate) h: u32,
    /// Screen points per image pixel.
    pub(crate) sx: f32,
    pub(crate) sy: f32,
    /// Largest pan offset on each axis: zero where the image fits the canvas, otherwise how far the
    /// image moves before its edge enters the canvas.
    pub(crate) pan_limit: Vec2,
}

impl ImageLayout {
    /// The screen rectangle of `crop`, given in view pixels.
    fn screen_rect(&self, crop: Crop) -> Rect {
        Rect::from_min_size(
            self.shown.min + Vec2::new(crop.x as f32 * self.sx, crop.y as f32 * self.sy),
            Vec2::new(crop.w as f32 * self.sx, crop.h as f32 * self.sy),
        )
    }
    /// The screen position `p` in view pixels, clamped to the image.
    fn view_point(&self, p: Pos2) -> [f32; 2] {
        [
            ((p.x - self.shown.min.x) / self.sx).clamp(0.0, self.w as f32),
            ((p.y - self.shown.min.y) / self.sy).clamp(0.0, self.h as f32),
        ]
    }
    /// The view pixel under the screen position `p`, clamped to the image.
    fn pixel_at(&self, p: Pos2) -> (u32, u32) {
        (
            ((p.x - self.shown.min.x) / self.sx).floor().clamp(0.0, self.w.saturating_sub(1) as f32) as u32,
            ((p.y - self.shown.min.y) / self.sy).floor().clamp(0.0, self.h.saturating_sub(1) as f32) as u32,
        )
    }
    /// The pixel boundary at or before the screen position `p` on each axis, from 0 to the image size.
    fn boundary_at(&self, p: Pos2) -> (u32, u32) {
        (
            ((p.x - self.shown.min.x) / self.sx).clamp(0.0, self.w as f32) as u32,
            ((p.y - self.shown.min.y) / self.sy).clamp(0.0, self.h as f32) as u32,
        )
    }
}

/// Whether to draw original-resolution tiles instead of the preview texture, from the screen
/// `physical_scale` and the `preview_scale` of the texture, both in pixels per source pixel: when
/// the preview would be magnified by more than 1 % on an axis, or when the Large fit shows the image
/// reduced once navigation has `settled`.
fn needs_tiles(fit: Fit, settled: bool, physical_scale: (f32, f32), preview_scale: (f32, f32)) -> bool {
    (settled && fit == Fit::Large && physical_scale.0 < 0.999)
        || physical_scale.0 > preview_scale.0 * 1.01
        || physical_scale.1 > preview_scale.1 * 1.01
}

/// What a drag starting at `p` does to the selection drawn at `sel`: 2–5 for the left-top,
/// right-top, left-bottom and right-bottom corners, 6–9 for the left, right, top and bottom edges,
/// 1 inside to move it, and 0 outside. Corners and edges also catch a pointer slightly outside.
fn selection_drag_kind(sel: Rect, p: Pos2) -> u8 {
    let corner = [sel.left_top(), sel.right_top(), sel.left_bottom(), sel.right_bottom()]
        .iter()
        .position(|q| q.distance(p) < 14.0);
    let edge = if p.y >= sel.top() - 10.0 && p.y <= sel.bottom() + 10.0 && (p.x - sel.left()).abs() < 10.0 {
        Some(6)
    } else if p.y >= sel.top() - 10.0 && p.y <= sel.bottom() + 10.0 && (p.x - sel.right()).abs() < 10.0 {
        Some(7)
    } else if p.x >= sel.left() - 10.0 && p.x <= sel.right() + 10.0 && (p.y - sel.top()).abs() < 10.0 {
        Some(8)
    } else if p.x >= sel.left() - 10.0 && p.x <= sel.right() + 10.0 && (p.y - sel.bottom()).abs() < 10.0 {
        Some(9)
    } else {
        None
    };
    corner.map(|n| n as u8 + 2).or(edge).unwrap_or(if sel.contains(p) { 1 } else { 0 })
}

/// The selection after the drag `(start, original, kind)` reaches the screen position `p` on the
/// image laid out as `layout`, in view pixels. `kind` is a [`selection_drag_kind`]: 1 moves the
/// selection, corners and edges resize it (around its center with `alt`), and 0 draws a new one from
/// `start`. `view_ratio` keeps the width-to-height ratio of a resize or a new selection.
fn dragged_crop(
    layout: &ImageLayout,
    (start, original, kind): (Pos2, Crop, u8),
    p: Pos2,
    alt: bool,
    view_ratio: Option<f32>,
) -> Crop {
    let ImageLayout { w, h, sx, sy, .. } = *layout;
    let dx = ((p.x - start.x) / sx).round() as i64;
    let dy = ((p.y - start.y) / sy).round() as i64;
    let mut c = original;
    if kind == 1 {
        c.x = (original.x as i64 + dx).clamp(0, (w - c.w) as i64) as u32;
        c.y = (original.y as i64 + dy).clamp(0, (h - c.h) as i64) as u32;
    } else if (2..=9).contains(&kind) && alt {
        c = original.resize_centered(kind, dx, dy, w, h, view_ratio);
    } else if kind >= 6 {
        c = original.resize_side(kind, if kind == 6 || kind == 7 { dx } else { dy }, w, h, view_ratio);
    } else {
        let anchor = if kind >= 2 {
            match kind {
                2 => (original.x + original.w, original.y + original.h),
                3 => (original.x, original.y + original.h),
                4 => (original.x + original.w, original.y),
                _ => (original.x, original.y),
            }
        } else {
            layout.boundary_at(start)
        };
        let (px, py) = layout.boundary_at(p);
        let mut cw = anchor.0.abs_diff(px).max(1);
        let mut ch = anchor.1.abs_diff(py).max(1);
        if let Some(r) = view_ratio {
            if cw as f32 / ch as f32 > r {
                cw = (ch as f32 * r).round().max(1.0) as u32;
            } else {
                ch = (cw as f32 / r).round().max(1.0) as u32;
            }
        }
        c = Crop {
            x: if px < anchor.0 { anchor.0.saturating_sub(cw) } else { anchor.0 },
            y: if py < anchor.1 { anchor.1.saturating_sub(ch) } else { anchor.1 },
            w: cw,
            h: ch,
        };
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w` × `h` image drawn at (100, 50) with `sx` × `sy` screen points per pixel.
    fn layout(w: u32, h: u32, sx: f32, sy: f32) -> ImageLayout {
        let shown = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(w as f32 * sx, h as f32 * sy));
        ImageLayout {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            shown,
            source_shown: shown,
            w,
            h,
            sx,
            sy,
            pan_limit: Vec2::ZERO,
        }
    }

    #[test]
    fn selection_maps_to_scaled_screen_rectangle() {
        let rect = layout(400, 300, 2.0, 0.5).screen_rect(Crop { x: 10, y: 20, w: 30, h: 40 });
        assert_eq!(rect, Rect::from_min_size(Pos2::new(120.0, 60.0), Vec2::new(60.0, 20.0)));
    }

    #[test]
    fn pixel_under_pointer_floors_and_stays_inside_the_image() {
        let l = layout(400, 300, 2.0, 2.0);
        assert_eq!(l.pixel_at(Pos2::new(110.0, 50.0)), (5, 0));
        assert_eq!(l.pixel_at(Pos2::new(111.9, 53.9)), (5, 1));
        assert_eq!(l.pixel_at(Pos2::new(0.0, 0.0)), (0, 0));
        assert_eq!(l.pixel_at(Pos2::new(900.0, 650.0)), (399, 299));
        assert_eq!(layout(0, 0, 1.0, 1.0).pixel_at(Pos2::new(300.0, 300.0)), (0, 0));
    }

    #[test]
    fn pixel_boundary_reaches_the_far_image_edge() {
        let l = layout(400, 300, 2.0, 2.0);
        assert_eq!(l.boundary_at(Pos2::new(111.9, 53.9)), (5, 1));
        assert_eq!(l.boundary_at(Pos2::new(900.0, 650.0)), (400, 300));
        assert_eq!(l.boundary_at(Pos2::new(-5.0, -5.0)), (0, 0));
    }

    #[test]
    fn tiles_replace_a_magnified_preview_or_a_settled_reduced_large_fit() {
        assert!(!needs_tiles(Fit::All, true, (0.5, 0.5), (0.5, 0.5)));
        assert!(!needs_tiles(Fit::All, true, (0.505, 0.505), (0.5, 0.5)));
        assert!(needs_tiles(Fit::All, true, (0.51, 0.5), (0.5, 0.5)));
        assert!(needs_tiles(Fit::Stretch, false, (0.5, 0.51), (0.5, 0.5)));
        assert!(needs_tiles(Fit::Large, true, (0.5, 0.5), (0.5, 0.5)));
        assert!(!needs_tiles(Fit::Large, false, (0.5, 0.5), (0.5, 0.5)));
        assert!(!needs_tiles(Fit::Large, true, (1.0, 1.0), (1.0, 1.0)));
    }

    #[test]
    fn drag_kind_prefers_corners_then_edges_then_inside() {
        let sel = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(300.0, 200.0));
        assert_eq!(selection_drag_kind(sel, Pos2::new(105.0, 105.0)), 2);
        assert_eq!(selection_drag_kind(sel, Pos2::new(310.0, 95.0)), 3);
        assert_eq!(selection_drag_kind(sel, Pos2::new(100.0, 200.0)), 4);
        assert_eq!(selection_drag_kind(sel, Pos2::new(299.0, 199.0)), 5);
        assert_eq!(selection_drag_kind(sel, Pos2::new(91.0, 150.0)), 6);
        assert_eq!(selection_drag_kind(sel, Pos2::new(305.0, 150.0)), 7);
        assert_eq!(selection_drag_kind(sel, Pos2::new(200.0, 95.0)), 8);
        assert_eq!(selection_drag_kind(sel, Pos2::new(200.0, 209.0)), 9);
        assert_eq!(selection_drag_kind(sel, Pos2::new(200.0, 150.0)), 1);
        assert_eq!(selection_drag_kind(sel, Pos2::new(90.0, 150.0)), 0);
        assert_eq!(selection_drag_kind(sel, Pos2::new(200.0, 220.0)), 0);
    }

    #[test]
    fn moving_a_selection_keeps_it_inside_the_image() {
        let l = layout(400, 300, 2.0, 2.0);
        let c = Crop { x: 10, y: 10, w: 100, h: 50 };
        let start = Pos2::new(200.0, 100.0);
        assert_eq!(
            dragged_crop(&l, (start, c, 1), start + Vec2::new(41.0, -20.0), false, None),
            Crop { x: 31, y: 0, ..c }
        );
        assert_eq!(
            dragged_crop(&l, (start, c, 1), Pos2::new(2000.0, 2000.0), false, None),
            Crop { x: 300, y: 250, ..c }
        );
    }

    #[test]
    fn new_selection_spans_from_the_press_in_any_direction() {
        let l = layout(400, 300, 2.0, 2.0);
        let one = Crop { x: 50, y: 25, w: 1, h: 1 };
        let start = Pos2::new(200.0, 100.0);
        assert_eq!(
            dragged_crop(&l, (start, one, 0), Pos2::new(260.0, 140.0), false, None),
            Crop { x: 50, y: 25, w: 30, h: 20 }
        );
        assert_eq!(
            dragged_crop(&l, (start, one, 0), Pos2::new(0.0, 0.0), false, None),
            Crop { x: 0, y: 0, w: 50, h: 25 }
        );
        assert_eq!(dragged_crop(&l, (start, one, 0), start, false, None), Crop { x: 50, y: 25, w: 1, h: 1 });
        assert_eq!(
            dragged_crop(&l, (start, one, 0), Pos2::new(260.0, 140.0), false, Some(1.0)),
            Crop { x: 50, y: 25, w: 20, h: 20 }
        );
    }

    #[test]
    fn corner_drag_keeps_the_opposite_corner_unless_alt_centers_it() {
        let l = layout(400, 300, 1.0, 1.0);
        let c = Crop { x: 100, y: 100, w: 100, h: 50 };
        let start = Pos2::new(200.0, 150.0);
        assert_eq!(
            dragged_crop(&l, (start, c, 2), Pos2::new(160.0, 130.0), false, None),
            Crop { x: 60, y: 80, w: 140, h: 70 }
        );
        let centered = dragged_crop(&l, (start, c, 2), Pos2::new(160.0, 130.0), true, None);
        assert_eq!(centered, c.resize_centered(2, -40, -20, 400, 300, None));
        assert_eq!(2 * centered.x + centered.w, 2 * c.x + c.w);
    }

    #[test]
    fn edge_drag_resizes_along_its_own_axis() {
        let l = layout(400, 300, 2.0, 2.0);
        let c = Crop { x: 100, y: 100, w: 100, h: 50 };
        let start = Pos2::new(300.0, 250.0);
        let moved = start + Vec2::new(20.0, 40.0);
        assert_eq!(dragged_crop(&l, (start, c, 6), moved, false, None), c.resize_side(6, 10, 400, 300, None));
        assert_eq!(dragged_crop(&l, (start, c, 9), moved, false, None), c.resize_side(9, 20, 400, 300, None));
    }
}
