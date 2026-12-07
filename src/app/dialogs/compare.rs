//! The Compare images dialog: the open image beside another one, with zoom and scrolling kept
//! in step, and an optional difference image.

use super::Outcome;
use crate::{app::App, backend, i18n::t, pixels};
use eframe::egui::{self, Color32, Rect, Sense, Vec2};
use image::RgbaImage;
use std::{path::PathBuf, sync::Arc};

/// A compared image and its texture.
struct Side {
    pixels: Arc<RgbaImage>,
    texture: Option<egui::TextureHandle>,
}

/// State of the Compare images dialog.
pub(crate) struct Compare {
    left: Side,
    right: Option<(PathBuf, Side)>,
    /// The per-pixel difference, amplified, once computed.
    difference: Option<Side>,
    show_difference: bool,
    /// Screen points per image pixel; `None` fits the larger image.
    zoom: Option<f32>,
    /// The image pixel at the top-left corner of each pane.
    offset: Vec2,
}

impl Compare {
    pub(crate) fn new(image: Arc<RgbaImage>) -> Self {
        Self {
            left: Side { pixels: image, texture: None },
            right: None,
            difference: None,
            show_difference: false,
            zoom: None,
            offset: Vec2::ZERO,
        }
    }
}

/// The absolute difference of each channel where both images have pixels, amplified four times
/// so that small changes show.
pub fn difference(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    let (w, h) = (a.width().min(b.width()), a.height().min(b.height()));
    RgbaImage::from_fn(w, h, |x, y| {
        let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
        let d = |c: usize| (u16::from(p[c].abs_diff(q[c])) * 4).min(255) as u8;
        image::Rgba([d(0), d(1), d(2), 255])
    })
}

fn texture(ctx: &egui::Context, name: &str, side: &mut Side) -> egui::TextureId {
    side.texture
        .get_or_insert_with(|| {
            let limit = ctx.input(|i| i.max_texture_side) as u32;
            ctx.load_texture(name, pixels::display_image(&side.pixels, limit).0, egui::TextureOptions::LINEAR)
        })
        .id()
}

/// Draws `side` in `pane` at `zoom` with `offset` at the pane's corner.
fn paint(ui: &egui::Ui, pane: Rect, side: &mut Side, name: &str, zoom: f32, offset: Vec2) {
    let id = texture(ui.ctx(), name, side);
    let size = Vec2::new(side.pixels.width() as f32, side.pixels.height() as f32) * zoom;
    let rect = Rect::from_min_size(pane.min - offset * zoom, size);
    let painter = ui.painter_at(pane);
    painter.rect_filled(pane, 0.0, Color32::from_gray(24));
    painter.image(id, rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

/// Shows both images; dragging or the mouse wheel over either pane moves or zooms both.
/// Shows `path` on the right.
fn load_right(app: &mut App, state: &mut Compare, path: PathBuf) {
    match backend::load(&path) {
        Ok(loaded) => {
            state.difference = None;
            state.right = Some((path, Side { pixels: loaded.pixels, texture: None }));
        }
        Err(error) => app.fail(error),
    }
}

/// The image `step` places after the one on the right (or after the open one) in the folder,
/// wrapping around; `None` when there is no other image.
fn neighbour(app: &App, state: &Compare, step: isize) -> Option<PathBuf> {
    let files = &app.document.files;
    let base = state.right.as_ref().map(|(p, _)| p).or(app.document.path.as_ref())?;
    let index = files.iter().position(|f| f == base)?;
    let next = (index as isize + step).rem_euclid(files.len() as isize) as usize;
    (next != index).then(|| files[next].clone())
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Compare) -> Outcome {
    let screen = ui.ctx().screen_rect().size();
    ui.horizontal(|ui| {
        if ui.button(t("Choose image")).clicked() {
            let mut dialog = crate::platform::file_dialog();
            if let Some(parent) = app.document.path.as_ref().and_then(|p| p.parent()) {
                dialog = dialog.set_directory(parent);
            }
            if let Some(path) = dialog.pick_file() {
                load_right(app, state, path);
            }
        }
        for (label, step) in [("Previous image", -1), ("Next image", 1)] {
            let neighbour = neighbour(app, state, step);
            if ui.add_enabled(neighbour.is_some(), egui::Button::new(t(label))).clicked() {
                if let Some(path) = neighbour {
                    load_right(app, state, path);
                }
            }
        }
        ui.add_enabled_ui(state.right.is_some(), |ui| {
            ui.checkbox(&mut state.show_difference, t("Show the difference"));
        });
        if ui.button(t("Fit")).clicked() {
            state.zoom = None;
            state.offset = Vec2::ZERO;
        }
        if ui.button("100%").clicked() {
            state.zoom = Some(1.0 / ui.ctx().pixels_per_point());
        }
    });
    let pane_size = Vec2::new(((screen.x * 0.85).min(1600.0) - 12.0) / 2.0, (screen.y * 0.6).max(200.0));
    let largest = {
        let mut size = Vec2::new(state.left.pixels.width() as f32, state.left.pixels.height() as f32);
        if let Some((_, right)) = &state.right {
            size = size.max(Vec2::new(right.pixels.width() as f32, right.pixels.height() as f32));
        }
        size
    };
    let zoom = state.zoom.unwrap_or_else(|| (pane_size.x / largest.x).min(pane_size.y / largest.y));
    if state.show_difference && state.difference.is_none() {
        if let Some((_, right)) = &state.right {
            state.difference =
                Some(Side { pixels: Arc::new(difference(&state.left.pixels, &right.pixels)), texture: None });
        }
    }
    let mut interaction = None;
    ui.horizontal(|ui| {
        let (left_pane, left) = ui.allocate_exact_size(pane_size, Sense::drag());
        paint(ui, left_pane, &mut state.left, "compare-left", zoom, state.offset);
        let (right_pane, right) = ui.allocate_exact_size(pane_size, Sense::drag());
        let shown = if state.show_difference {
            state.difference.as_mut()
        } else {
            state.right.as_mut().map(|(_, side)| side)
        };
        match shown {
            Some(side) => {
                let name = if state.show_difference { "compare-difference" } else { "compare-right" };
                paint(ui, right_pane, side, name, zoom, state.offset);
            }
            None => {
                ui.painter().rect_filled(right_pane, 0.0, Color32::from_gray(24));
                ui.painter().text(
                    right_pane.center(),
                    egui::Align2::CENTER_CENTER,
                    t("Choose the image to compare"),
                    egui::FontId::proportional(15.0),
                    Color32::GRAY,
                );
            }
        }
        for (response, pane) in [(left, left_pane), (right, right_pane)] {
            if response.dragged() {
                interaction = Some((response.drag_delta(), 0.0, pane));
            } else if response.hovered() {
                let scroll = ui.ctx().input(|i| i.raw_scroll_delta.y);
                if scroll != 0.0 {
                    interaction = Some((Vec2::ZERO, scroll, pane));
                }
            }
        }
    });
    if let Some((drag, scroll, pane)) = interaction {
        state.offset -= drag / zoom;
        if scroll != 0.0 {
            let factor = if scroll > 0.0 { 1.15 } else { 1.0 / 1.15 };
            let new_zoom = (zoom * factor).clamp(0.01, 32.0);
            if let Some(pointer) = ui.ctx().input(|i| i.pointer.hover_pos()) {
                // Keep the pixel under the pointer in place.
                let at = (pointer - pane.min) / zoom + state.offset;
                state.offset = at - (pointer - pane.min) / new_zoom;
            }
            state.zoom = Some(new_zoom);
        }
    }
    let describe = |image: &RgbaImage| format!("{} × {}", image.width(), image.height());
    ui.horizontal(|ui| {
        ui.label(format!("{} · {}", app.display_name(), describe(&state.left.pixels)));
        if let Some((path, side)) = &state.right {
            ui.separator();
            ui.label(format!(
                "{} · {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                describe(&side.pixels)
            ));
        }
    });
    Outcome::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difference_covers_the_overlap_and_amplifies() {
        let a = RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]));
        let b = RgbaImage::from_pixel(2, 4, image::Rgba([12, 20, 100, 0]));
        let d = difference(&a, &b);
        assert_eq!(d.dimensions(), (2, 2));
        assert_eq!(d.get_pixel(1, 1).0, [8, 0, 255, 255]);
    }
}
