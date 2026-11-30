//! Pointer input of the paint tools on the canvas.

use crate::{
    app::{messages::Message, ui::ImageLayout, App},
    editor::{CanvasBackdrop, ImagePlacement},
    paint, remove, text_layer, view_rotation,
};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use image::RgbaImage;
use std::{ops::ControlFlow, sync::Arc};

impl App {
    /// Paint tool input for one frame on the image laid out as `layout`.
    pub(crate) fn paint_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        layout: &ImageLayout,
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
        let frame = self.paint_frame(ctx, response, layout, &im);
        let PaintFrame { sx, sy, pressed, hovered, .. } = frame;
        if self.edits.editor.adjust_brush(ctx, ui, hovered, sx.abs().max(0.001), sy.abs().max(0.001)) {
            return;
        }
        if hovered {
            self.paint_cursor(ctx, ui, &frame);
        }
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
    /// Reads the pointer for this frame over the image laid out as `layout`.
    fn paint_frame(
        &self,
        ctx: &egui::Context,
        response: &egui::Response,
        layout: &ImageLayout,
        im: &RgbaImage,
    ) -> PaintFrame {
        let ImageLayout { shown, source_shown, sx, sy, .. } = *layout;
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
        PaintFrame {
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
        }
    }
    /// Draws the brush outline at the pointer and sets the pointer icon of the tool.
    fn paint_cursor(&self, ctx: &egui::Context, ui: &egui::Ui, frame: &PaintFrame) {
        let PaintFrame { sx, sy, pointer, .. } = *frame;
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
    /// Text tool: places a new text layer on press and lets the floating layer handle input.
    fn text_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        im: &Arc<RgbaImage>,
        frame: &PaintFrame,
    ) {
        let PaintFrame { pointer, pressed, hovered, .. } = *frame;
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
            text.canvas(ctx, ui, response, &frame.placement(), im.dimensions());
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
        let PaintFrame { pressed, hovered, .. } = *frame;
        self.edits.selection = None;
        if pressed && hovered {
            self.slideshow.active = false;
            self.animation.paused = true;
        }
        let placement = frame.placement();
        let backdrop = CanvasBackdrop {
            checker: &self.checker_texture,
            color: Color32::from_rgb(
                self.settings.screen_color[0],
                self.settings.screen_color[1],
                self.settings.screen_color[2],
            ),
            checkerboard: self.settings.checkerboard,
        };
        self.edits.editor.selection_input(ctx, ui, response, im, &placement, &backdrop);
    }
    /// Clone tool: forgets an origin taken from another image and draws the origin marker.
    fn draw_clone_origin(&mut self, ui: &egui::Ui, im: &Arc<RgbaImage>, frame: &PaintFrame) {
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
            let pos = frame.screen_point(source);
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
        let PaintFrame { sx, sy, pointer, released, .. } = *frame;
        let source_point = |p: Pos2| frame.source_point(p);
        if let (Some(start), Some(p)) = (self.edits.editor.start, pointer) {
            let shift = ctx.input(|i| i.modifiers.shift);
            let screen_point = self.constrained_screen_point(frame, start, p, shift);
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
                let cursor = frame.screen_point(point);
                self.edits.editor.cursor(ui.painter(), cursor, sx, sy);
            }
            self.extend_gesture(&im, point);
            self.preview_gesture(ctx, ui, &im, frame, start, point);
            ctx.request_repaint();
            if released {
                self.finish_gesture(ctx, im, start, point);
            }
        }
    }
    /// The screen point the pointer `p` stands for: with Shift, Arrow and Line snap their angle from `start`
    /// and Brush locks to the axis it first moves along. Without Shift the Brush axis lock is released.
    fn constrained_screen_point(
        &mut self,
        frame: &PaintFrame,
        start: [f32; 2],
        p: Pos2,
        shift: bool,
    ) -> Pos2 {
        let mut screen_point = p;
        if shift && matches!(self.edits.editor.tool, paint::Tool::Arrow | paint::Tool::Line) {
            let a = frame.screen_point(start);
            let snapped = paint::constrain([a.x, a.y], [p.x, p.y], true);
            screen_point = Pos2::new(snapped[0], snapped[1]);
        }
        if shift && self.edits.editor.tool == paint::Tool::Brush {
            let anchor = *self.edits.editor.constraint_anchor.get_or_insert_with(|| {
                let last = self.edits.editor.last.unwrap_or(start);
                let a = frame.screen_point(last);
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
        screen_point
    }
    /// Extends the gesture to `point`: strokes the brush or clone, or adds to the heal or remove path.
    fn extend_gesture(&mut self, im: &RgbaImage, point: [f32; 2]) {
        if let Some(last) = self.edits.editor.last {
            if point != last {
                if matches!(self.edits.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
                    self.edits.editor.stroke(im, last, point);
                }
                if matches!(self.edits.editor.tool, paint::Tool::Heal | paint::Tool::Remove) {
                    self.edits.editor.path.push(point);
                }
            }
        }
        self.edits.editor.last = Some(point);
    }
    /// Draws the preview of a shape, heal, remove, arrow or line gesture from `start` to `point`.
    fn preview_gesture(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        im: &RgbaImage,
        frame: &PaintFrame,
        start: [f32; 2],
        point: [f32; 2],
    ) {
        let PaintFrame { shown, source_shown, scale_x, scale_y, .. } = *frame;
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
                &frame.placement(),
            );
        }
        if matches!(self.edits.editor.tool, paint::Tool::Arrow | paint::Tool::Line) {
            let segments = if self.edits.editor.tool == paint::Tool::Line {
                vec![[start, point]]
            } else {
                paint::arrow_segments(start, point, self.edits.editor.diameter)
            };
            for [a, b] in segments {
                let a = frame.screen_point(a);
                let b = frame.screen_point(b);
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
    /// Where the image is drawn.
    fn placement(&self) -> ImagePlacement {
        ImagePlacement {
            shown: self.shown,
            source_rect: self.source_shown,
            scale: Vec2::new(self.scale_x, self.scale_y),
            rotation: self.rotation,
        }
    }
    /// The screen position of the source pixel position `p`.
    fn screen_point(&self, p: [f32; 2]) -> Pos2 {
        self.rotation.point(
            self.source_shown.min + Vec2::new(p[0] * self.scale_x, p[1] * self.scale_y),
            self.shown.center(),
        )
    }
    /// The source pixel position under the screen position `p`, clamped to the image.
    fn source_point(&self, p: Pos2) -> [f32; 2] {
        let p = self.rotation.inverse().point(p, self.shown.center());
        [
            ((p.x - self.source_shown.left()) / self.scale_x).clamp(0.0, self.size.0 as f32 - 0.001),
            ((p.y - self.source_shown.top()) / self.scale_y).clamp(0.0, self.size.1 as f32 - 0.001),
        ]
    }
}
