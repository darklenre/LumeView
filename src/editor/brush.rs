//! Brush gestures: Alt+right-drag size and hardness adjustment, the live stroke preview, the brush
//! cursor and the shape preview.

use super::Editor;
use crate::{
    i18n::t,
    paint::{self, Tool},
};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use image::RgbaImage;

impl Editor {
    pub fn adjust_brush(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        hovered: bool,
        scale_x: f32,
        scale_y: f32,
    ) -> bool {
        let (alt, pressed, down, position, focused) = ctx.input(|i| {
            (
                i.modifiers.alt,
                i.pointer.button_pressed(egui::PointerButton::Secondary),
                i.pointer.button_down(egui::PointerButton::Secondary),
                i.pointer.interact_pos(),
                i.viewport().focused != Some(false),
            )
        });
        self.suppress_context = false;
        if !matches!(self.tool, Tool::Brush | Tool::Clone | Tool::Heal | Tool::Remove) || !focused {
            self.sizing = None;
            return false;
        }
        if alt && pressed && hovered && self.start.is_none() {
            if let Some(position) = position {
                self.sizing = Some((position, self.diameter, self.hardness));
            }
        }
        let Some((anchor, diameter, hardness)) = self.sizing else {
            return false;
        };
        self.suppress_context = true;
        if let Some(position) = position {
            let delta = position - anchor;
            if alt {
                (self.diameter, self.hardness) =
                    brush_adjustment(diameter, hardness, delta, scale_x, self.tool == Tool::Brush);
            }
            egui::Area::new(egui::Id::new("brush-adjustment"))
                .order(egui::Order::Tooltip)
                .fixed_pos(position + Vec2::new(20.0, 24.0))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(format!("{}: {:.0} px", t("Tamanho"), self.diameter));
                        if self.tool == Tool::Brush {
                            ui.label(format!("{}: {:.0}%", t("Dureza"), self.hardness * 100.0));
                        }
                    });
                });
            self.cursor(ui.painter(), position, scale_x, scale_y);
        }
        ctx.set_cursor_icon(egui::CursorIcon::None);
        if !down {
            self.sizing = None;
        }
        true
    }
    pub fn begin_brush(&mut self, ctx: &egui::Context, source: &RgbaImage) {
        self.pixels = Some(source.clone());
        let limit = ctx.input(|i| i.max_texture_side) as u32;
        let (preview, _) = crate::pixels::display_image(source, limit);
        self.texture = Some(ctx.load_texture("paint-live", preview, egui::TextureOptions::LINEAR));
    }
    pub fn stroke(&mut self, source: &RgbaImage, a: [f32; 2], b: [f32; 2]) {
        if let (Some(pixels), Some(texture)) = (&mut self.pixels, &mut self.texture) {
            let bounds = if self.tool == Tool::Clone {
                paint::clone_stamp(pixels, source, a, b, self.clone_offset.unwrap(), self.diameter, 1.0)
            } else {
                paint::brush(pixels, a, b, self.diameter, self.hardness, self.color)
            };
            if bounds.w == 0 || bounds.h == 0 {
                return;
            }
            let size = texture.size();
            let sx = size[0] as f32 / pixels.width() as f32;
            let sy = size[1] as f32 / pixels.height() as f32;
            let x = (bounds.x as f32 * sx).floor() as u32;
            let y = (bounds.y as f32 * sy).floor() as u32;
            let right = (((bounds.x + bounds.w) as f32 * sx).ceil() as u32).min(size[0] as u32);
            let bottom = (((bounds.y + bounds.h) as f32 * sy).ceil() as u32).min(size[1] as u32);
            let width = right - x;
            let height = bottom - y;
            if width == 0 || height == 0 {
                return;
            }
            // Small dirty tiles avoid uploading a large empty rectangle for diagonal strokes.
            for ty in (0..height).step_by(128) {
                for tx in (0..width).step_by(128) {
                    let tw = (width - tx).min(128);
                    let th = (height - ty).min(128);
                    let cx = (x + tx) as f32 / sx + tw as f32 / sx * 0.5;
                    let cy = (y + ty) as f32 / sy + th as f32 / sy * 0.5;
                    let dx = b[0] - a[0];
                    let dy = b[1] - a[1];
                    let length = dx * dx + dy * dy;
                    let t = if length > 0.0 { ((cx - a[0]) * dx + (cy - a[1]) * dy) / length } else { 0.0 }
                        .clamp(0.0, 1.0);
                    let distance = (cx - a[0] - t * dx).hypot(cy - a[1] - t * dy);
                    if distance > self.diameter * 0.5 + (tw as f32 / sx).hypot(th as f32 / sy) * 0.5 + 2.0 {
                        continue;
                    }
                    let mut patch = RgbaImage::new(tw, th);
                    for yy in 0..th {
                        for xx in 0..tw {
                            let px = (((x + tx + xx) as f32 + 0.5) / sx) as u32;
                            let py = (((y + ty + yy) as f32 + 0.5) / sy) as u32;
                            patch.put_pixel(
                                xx,
                                yy,
                                *pixels.get_pixel(px.min(pixels.width() - 1), py.min(pixels.height() - 1)),
                            );
                        }
                    }
                    texture.set_partial(
                        [(x + tx) as usize, (y + ty) as usize],
                        egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], patch.as_raw()),
                        egui::TextureOptions::LINEAR,
                    );
                }
            }
        }
    }
    pub fn cursor(&self, painter: &egui::Painter, point: Pos2, sx: f32, sy: f32) {
        if !matches!(self.tool, Tool::Brush | Tool::Heal | Tool::Remove | Tool::Clone) {
            return;
        }
        let radius = brush_radius(self.diameter, sx, sy);
        for (width, color) in [(3.0_f32, Color32::BLACK), (1.0_f32, Color32::WHITE)] {
            painter.add(egui::epaint::EllipseShape::stroke(point, radius, Stroke::new(width, color)));
        }
    }
    pub fn shape_preview(&self, painter: &egui::Painter, rect: Rect, scale: f32) {
        let color = Color32::from_rgb(self.color[0], self.color[1], self.color[2]);
        let fill = Color32::from_rgb(self.fill_color[0], self.fill_color[1], self.fill_color[2]);
        if self.filled {
            if self.tool == Tool::Rectangle {
                painter.rect_filled(rect, 0.0, fill);
            } else {
                painter.add(egui::epaint::EllipseShape::filled(rect.center(), rect.size() * 0.5, fill));
            }
        }
        if self.tool == Tool::Rectangle {
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(self.diameter * scale, color),
                egui::StrokeKind::Middle,
            );
        } else {
            painter.add(egui::epaint::EllipseShape::stroke(
                rect.center(),
                rect.size() * 0.5,
                Stroke::new(self.diameter * scale, color),
            ));
        }
    }
}

fn brush_radius(diameter: f32, sx: f32, sy: f32) -> Vec2 {
    Vec2::new(diameter * sx * 0.5, diameter * sy * 0.5)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_tracks_source_diameter_at_zoom_and_stretch() {
        assert_eq!(brush_radius(32.0, 1.0, 1.0), Vec2::splat(16.0));
        assert_eq!(brush_radius(32.0, 0.5, 0.5), Vec2::splat(8.0));
        assert_eq!(brush_radius(32.0, 2.0, 0.5), Vec2::new(32.0, 8.0));
    }
}

fn brush_adjustment(
    diameter: f32,
    hardness: f32,
    delta: Vec2,
    scale: f32,
    adjust_hardness: bool,
) -> (f32, f32) {
    (
        (diameter + delta.x / scale.max(0.001)).clamp(1.0, 512.0),
        if adjust_hardness { (hardness - delta.y / 200.0).clamp(0.0, 1.0) } else { hardness },
    )
}
#[cfg(test)]
mod adjustment_tests {
    use super::*;
    #[test]
    fn zoom_scaling_and_limits() {
        assert_eq!(brush_adjustment(32.0, 0.8, Vec2::new(20.0, 100.0), 2.0, false), (42.0, 0.8));
        assert_eq!(brush_adjustment(32.0, 0.8, Vec2::new(20.0, 60.0), 2.0, true), (42.0, 0.5));
        assert_eq!(brush_adjustment(32.0, 0.8, Vec2::new(-1000.0, -1000.0), 1.0, true), (1.0, 1.0));
        assert_eq!(brush_adjustment(32.0, 0.8, Vec2::new(1000.0, 1000.0), 1.0, true), (512.0, 0.0));
    }
}
