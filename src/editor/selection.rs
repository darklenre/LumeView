//! The Select tool: dragging out a selection rectangle, lifting it into a floating selection, and
//! moving the floating selection (Ctrl+drag moves a copy).

use super::Editor;
use crate::{model::Crop, view_rotation::Rotation};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use image::RgbaImage;
use std::sync::Arc;

pub struct Floating {
    pub source: Crop,
    pub offset: [i32; 2],
    pub copy: bool,
    pub texture: egui::TextureHandle,
    pub image: std::sync::Weak<RgbaImage>,
    pub grab: Option<([f32; 2], [i32; 2])>,
}

/// Where the image is drawn on the canvas.
pub(crate) struct ImagePlacement {
    /// The rotated image on screen.
    pub(crate) shown: Rect,
    /// The unrotated image rectangle that `rotation` maps onto `shown`.
    pub(crate) source_rect: Rect,
    /// Screen points per source pixel along the source axes.
    pub(crate) scale: Vec2,
    pub(crate) rotation: Rotation,
}

/// What the canvas shows behind the image: the screen color, optionally covered by the checkerboard.
pub(crate) struct CanvasBackdrop<'a> {
    pub(crate) checker: &'a egui::TextureHandle,
    pub(crate) color: Color32,
    pub(crate) checkerboard: bool,
}

impl ImagePlacement {
    /// Source pixel coordinates under screen point `p`, clamped to the image.
    fn source_point(&self, p: Pos2, im: &RgbaImage) -> [f32; 2] {
        let p = self.rotation.inverse().point(p, self.shown.center());
        [
            ((p.x - self.source_rect.left()) / self.scale.x).clamp(0.0, im.width() as f32),
            ((p.y - self.source_rect.top()) / self.scale.y).clamp(0.0, im.height() as f32),
        ]
    }
    /// Screen rectangle of the source region `c` moved by `offset` pixels.
    fn screen_rect(&self, c: Crop, offset: [i32; 2]) -> Rect {
        let min = self.source_rect.min
            + Vec2::new(
                (c.x as i32 + offset[0]) as f32 * self.scale.x,
                (c.y as i32 + offset[1]) as f32 * self.scale.y,
            );
        let rect = Rect::from_min_size(min, Vec2::new(c.w as f32 * self.scale.x, c.h as f32 * self.scale.y));
        self.rotation.rect(rect, self.shown.center())
    }
}

impl Editor {
    /// Select tool input for one frame: starts, grows and lifts a selection, moves the floating
    /// selection and paints both.
    pub fn selection_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        im: &Arc<RgbaImage>,
        placement: &ImagePlacement,
        backdrop: &CanvasBackdrop,
    ) {
        self.drop_floating_of_other_image(im);
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let pressed = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
        let released = ctx.input(|i| {
            i.pointer.button_released(egui::PointerButton::Primary) || i.viewport().focused == Some(false)
        });
        if released && pointer.is_none() {
            self.start = None;
            self.last = None;
            if let Some(f) = &mut self.floating {
                f.grab = None;
            }
        }
        if response.hovered() {
            ctx.set_cursor_icon(if self.floating.is_some() {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Crosshair
            });
        }
        if pressed && response.hovered() {
            self.press(ctx, im, placement, primary_press_position(ctx).or(pointer));
        }
        if let Some(f) = &mut self.floating {
            f.drag(ctx, im, placement, pointer, released);
            f.paint(ui.painter(), placement, backdrop);
        } else if let (Some(start), Some(p)) = (self.start, pointer) {
            let p = placement.source_point(p, im);
            self.last = Some(p);
            let c = selection_crop(start, p);
            if c.w > 0 && c.h > 0 {
                selection_border(ui.painter(), placement.screen_rect(c, [0, 0]));
                if released {
                    self.floating = Some(Floating::lift(ctx, im, c));
                }
            }
            if released {
                self.start = None;
                self.last = None;
            }
        }
    }
    /// Forgets a floating selection lifted from an image other than `im`.
    fn drop_floating_of_other_image(&mut self, im: &Arc<RgbaImage>) {
        if self
            .floating
            .as_ref()
            .is_some_and(|f| !f.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, im)))
        {
            self.floating = None;
        }
    }
    /// A press at `origin` inside the image grabs the floating selection when it hits it, or starts a
    /// new selection when there is none.
    fn press(
        &mut self,
        ctx: &egui::Context,
        im: &RgbaImage,
        placement: &ImagePlacement,
        origin: Option<Pos2>,
    ) {
        if let Some(origin) = origin.filter(|p| placement.shown.contains(*p)) {
            let p = placement.source_point(origin, im);
            if let Some(f) = &mut self.floating {
                if placement.screen_rect(f.source, f.offset).contains(origin) {
                    f.grab = Some((p, f.offset));
                    f.copy = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
                }
            } else {
                self.start = Some(p);
                self.last = Some(p);
            }
        }
    }
}

impl Floating {
    /// Copies the `c` region of `im` into a new floating selection at its original place.
    fn lift(ctx: &egui::Context, im: &Arc<RgbaImage>, c: Crop) -> Self {
        let patch = image::imageops::crop_imm(&**im, c.x, c.y, c.w, c.h).to_image();
        let limit = ctx.input(|i| i.max_texture_side) as u32;
        let (patch, _) = crate::pixels::display_image(&patch, limit);
        let texture = ctx.load_texture("floating-selection", patch, egui::TextureOptions::LINEAR);
        Floating { source: c, offset: [0, 0], copy: false, texture, image: Arc::downgrade(im), grab: None }
    }
    /// Moves a grabbed selection with the pointer, keeping it inside the image.
    fn drag(
        &mut self,
        ctx: &egui::Context,
        im: &RgbaImage,
        placement: &ImagePlacement,
        pointer: Option<Pos2>,
        released: bool,
    ) {
        if let (Some((origin, offset)), Some(p)) = (self.grab, pointer) {
            let p = placement.source_point(p, im);
            self.offset = [
                (offset[0] + (p[0] - origin[0]).round() as i32)
                    .clamp(-(self.source.x as i32), (im.width() - self.source.x - self.source.w) as i32),
                (offset[1] + (p[1] - origin[1]).round() as i32)
                    .clamp(-(self.source.y as i32), (im.height() - self.source.y - self.source.h) as i32),
            ];
            if released {
                self.grab = None;
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    /// Paints the hole a moved (not copied) selection leaves, the selection at its offset and its border.
    fn paint(&self, painter: &egui::Painter, placement: &ImagePlacement, backdrop: &CanvasBackdrop) {
        if !self.copy && self.offset != [0, 0] {
            let hole = placement.screen_rect(self.source, [0, 0]);
            painter.rect_filled(hole, 0.0, backdrop.color);
            if backdrop.checkerboard {
                painter.image(
                    backdrop.checker.id(),
                    hole,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(hole.width() / 32.0, hole.height() / 32.0)),
                    Color32::WHITE,
                );
            }
        }
        if self.offset != [0, 0] {
            let min = placement.source_rect.min
                + Vec2::new(
                    (self.source.x as i32 + self.offset[0]) as f32 * placement.scale.x,
                    (self.source.y as i32 + self.offset[1]) as f32 * placement.scale.y,
                );
            placement.rotation.paint(
                painter,
                self.texture.id(),
                Rect::from_min_size(
                    min,
                    Vec2::new(
                        self.source.w as f32 * placement.scale.x,
                        self.source.h as f32 * placement.scale.y,
                    ),
                ),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                placement.shown.center(),
            );
        }
        selection_border(painter, placement.screen_rect(self.source, self.offset));
    }
}

/// Position of this frame's primary button press, falling back to the pointer's press origin.
fn primary_press_position(ctx: &egui::Context) -> Option<Pos2> {
    ctx.input(|i| {
        i.events
            .iter()
            .find_map(|e| match e {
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
}
/// Whole-pixel source region spanned by a drag from `start` to `p`.
fn selection_crop(start: [f32; 2], p: [f32; 2]) -> Crop {
    let x = start[0].min(p[0]).floor() as u32;
    let y = start[1].min(p[1]).floor() as u32;
    let w = (start[0].max(p[0]).ceil() as u32).saturating_sub(x);
    let h = (start[1].max(p[1]).ceil() as u32).saturating_sub(y);
    Crop { x, y, w, h }
}
fn selection_border(p: &egui::Painter, rect: Rect) {
    p.rect_stroke(rect, 0.0, Stroke::new(3.0_f32, Color32::BLACK), egui::StrokeKind::Inside);
    p.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, Color32::WHITE), egui::StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_crop_covers_every_touched_pixel_in_either_drag_direction() {
        assert_eq!(selection_crop([10.4, 20.6], [3.2, 5.0]), Crop { x: 3, y: 5, w: 8, h: 16 });
        assert_eq!(selection_crop([3.2, 5.0], [10.4, 20.6]), Crop { x: 3, y: 5, w: 8, h: 16 });
        assert_eq!(selection_crop([5.0, 5.0], [5.0, 9.0]), Crop { x: 5, y: 5, w: 0, h: 4 });
    }
}
