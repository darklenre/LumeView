//! The geometry dialog: fine rotation, skew, frames, shape masks, drop shadows and tiled images,
//! each with its settings and a preview.

use super::Outcome;
use crate::{
    app::App,
    geometry::{self, FrameLayer, FrameStyle, MaskShape, Rotation},
    i18n::t,
};
use eframe::egui;
use image::RgbaImage;

/// One geometric operation with its settings.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Operation {
    Rotate(Rotation),
    Skew { x: f32, y: f32, background: [u8; 4] },
    Frame { layers: [FrameLayer; 4], count: usize },
    Mask { shape: MaskShape, radius: f32 },
    Shadow { offset: (i32, i32), softness: f32, color: [u8; 4], background: [u8; 4] },
    Tile { columns: u32, rows: u32, spacing: u32, background: [u8; 4] },
}

const WHITE: [u8; 4] = [255, 255, 255, 255];

/// Positions of the operations in [`Operation::catalog`].
pub(crate) const ROTATION: usize = 0;
pub(crate) const SKEW: usize = 1;
pub(crate) const FRAME: usize = 2;
pub(crate) const MASK: usize = 3;
pub(crate) const SHADOW: usize = 4;
pub(crate) const TILE: usize = 5;

impl Operation {
    /// Every operation with its default settings, in the order of the dialog's list.
    pub(crate) fn catalog() -> Vec<Operation> {
        let layer = |width, color, style| FrameLayer { width, color, style };
        vec![
            Operation::Rotate(Rotation { degrees: 0.0, keep_size: false, smooth: true, background: WHITE }),
            Operation::Skew { x: 15.0, y: 0.0, background: WHITE },
            Operation::Frame {
                layers: [
                    layer(4, [40, 40, 40, 255], FrameStyle::Flat),
                    layer(24, [235, 230, 220, 255], FrameStyle::Flat),
                    layer(12, [120, 80, 40, 255], FrameStyle::Raised),
                    layer(4, [60, 40, 20, 255], FrameStyle::Sunken),
                ],
                count: 2,
            },
            Operation::Mask { shape: MaskShape::RoundedCorners, radius: 0.1 },
            Operation::Shadow { offset: (12, 12), softness: 8.0, color: [0, 0, 0, 160], background: WHITE },
            Operation::Tile { columns: 3, rows: 2, spacing: 0, background: WHITE },
        ]
    }
    fn name(&self) -> String {
        match self {
            Operation::Rotate(_) => t("Fine rotation"),
            Operation::Skew { .. } => t("Skew"),
            Operation::Frame { .. } => t("Add border / frame"),
            Operation::Mask { .. } => t("Shape and rounded corners"),
            Operation::Shadow { .. } => t("Drop shadow"),
            Operation::Tile { .. } => t("Create tiled image"),
        }
    }
    pub(crate) fn apply(&self, image: &RgbaImage) -> RgbaImage {
        match *self {
            Operation::Rotate(rotation) => geometry::rotate(image, rotation),
            Operation::Skew { x, y, background } => geometry::skew(image, x, y, background),
            Operation::Frame { layers, count } => geometry::frame(image, &layers[..count.clamp(1, 4)]),
            Operation::Mask { shape, radius } => geometry::mask(image, shape, radius),
            Operation::Shadow { offset, softness, color, background } => {
                geometry::drop_shadow(image, offset, softness, color, background)
            }
            Operation::Tile { columns, rows, spacing, background } => {
                geometry::tile(image, columns, rows, spacing, background)
            }
        }
    }
    /// The operation with its pixel sizes scaled by `factor`, for a scaled-down preview.
    fn scaled(&self, factor: f32) -> Operation {
        let px = |v: u32| ((v as f32 * factor).round() as u32).max(u32::from(v > 0));
        let mut op = *self;
        match &mut op {
            Operation::Frame { layers, .. } => {
                for layer in layers {
                    layer.width = px(layer.width);
                }
            }
            Operation::Shadow { offset, softness, .. } => {
                *offset =
                    ((offset.0 as f32 * factor).round() as i32, (offset.1 as f32 * factor).round() as i32);
                *softness *= factor;
            }
            Operation::Tile { spacing, .. } => *spacing = px(*spacing),
            _ => {}
        }
        op
    }
    /// The settings controls; true when one changed.
    fn controls(&mut self, ui: &mut egui::Ui, straighten: &mut bool) -> bool {
        let mut changed = false;
        match self {
            Operation::Rotate(rotation) => {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut rotation.degrees, -180.0..=180.0)
                            .step_by(0.1)
                            .suffix("°")
                            .text(t("Angle (clockwise)")),
                    )
                    .changed();
                changed |= ui.checkbox(&mut rotation.keep_size, t("Keep the original size")).changed();
                changed |= ui.checkbox(&mut rotation.smooth, t("Smooth (antialiasing)")).changed();
                changed |= background(ui, &mut rotation.background);
                if ui.button(t("Straighten by drawing a line")).clicked() {
                    *straighten = true;
                }
            }
            Operation::Skew { x, y, background: color } => {
                changed |=
                    ui.add(egui::Slider::new(x, -60.0..=60.0).suffix("°").text(t("Horizontal"))).changed();
                changed |=
                    ui.add(egui::Slider::new(y, -60.0..=60.0).suffix("°").text(t("Vertical"))).changed();
                changed |= background(ui, color);
            }
            Operation::Frame { layers, count } => {
                changed |= ui.add(egui::Slider::new(count, 1..=4).text(t("Layers"))).changed();
                for (index, layer) in layers.iter_mut().take(*count).enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}.", index + 1));
                        changed |= ui
                            .add(egui::DragValue::new(&mut layer.width).range(0..=500).suffix(" px"))
                            .changed();
                        changed |= ui.color_edit_button_srgba_unmultiplied(&mut layer.color).changed();
                        for (style, label) in [
                            (FrameStyle::Flat, t("Flat")),
                            (FrameStyle::Raised, t("Raised")),
                            (FrameStyle::Sunken, t("Sunken")),
                        ] {
                            changed |= ui.radio_value(&mut layer.style, style, label).changed();
                        }
                    });
                }
                ui.small(t("Layer 1 is next to the image."));
            }
            Operation::Mask { shape, radius } => {
                ui.horizontal_wrapped(|ui| {
                    for (option, label) in [
                        (MaskShape::RoundedCorners, t("Rounded corners")),
                        (MaskShape::Circle, t("Circle")),
                        (MaskShape::Ellipse, t("Ellipse")),
                        (MaskShape::Hexagon, t("Hexagon")),
                        (MaskShape::Star, t("Star")),
                        (MaskShape::Heart, t("Heart")),
                    ] {
                        changed |= ui.radio_value(shape, option, label).changed();
                    }
                });
                if *shape == MaskShape::RoundedCorners {
                    changed |=
                        ui.add(egui::Slider::new(radius, 0.01..=0.5).text(t("Corner radius"))).changed();
                }
                ui.small(t("Outside the shape becomes transparent."));
            }
            Operation::Shadow { offset, softness, color, background: under } => {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut offset.0, -100..=100)
                            .suffix(" px")
                            .text(t("Horizontal offset")),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut offset.1, -100..=100).suffix(" px").text(t("Vertical offset")),
                    )
                    .changed();
                changed |= ui.add(egui::Slider::new(softness, 0.0..=50.0).text(t("Softness"))).changed();
                ui.horizontal(|ui| {
                    ui.label(t("Shadow color"));
                    changed |= ui.color_edit_button_srgba_unmultiplied(color).changed();
                });
                changed |= background(ui, under);
            }
            Operation::Tile { columns, rows, spacing, background: color } => {
                changed |= ui.add(egui::Slider::new(columns, 1..=20).text(t("Columns"))).changed();
                changed |= ui.add(egui::Slider::new(rows, 1..=20).text(t("Rows"))).changed();
                changed |=
                    ui.add(egui::Slider::new(spacing, 0..=200).suffix(" px").text(t("Spacing"))).changed();
                changed |= background(ui, color);
            }
        }
        changed
    }
}

/// A background colour with a Transparent option.
fn background(ui: &mut egui::Ui, color: &mut [u8; 4]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let mut transparent = color[3] == 0;
        if ui.checkbox(&mut transparent, t("Transparent background")).changed() {
            color[3] = if transparent { 0 } else { 255 };
            changed = true;
        }
        if !transparent {
            ui.label(t("Background color"));
            let mut rgb = [color[0], color[1], color[2]];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                color[..3].copy_from_slice(&rgb);
                changed = true;
            }
        }
    });
    changed
}

/// State of the geometry dialog.
pub(crate) struct Geometry {
    catalog: Vec<Operation>,
    selected: usize,
    thumbnail: RgbaImage,
    factor: f32,
    preview: Option<egui::TextureHandle>,
}

impl Geometry {
    pub(crate) fn new(image: &RgbaImage, catalog: Vec<Operation>, selected: usize) -> Self {
        let thumbnail = image::imageops::thumbnail(image, 320, 240);
        Self {
            factor: thumbnail.width() as f32 / image.width().max(1) as f32,
            thumbnail,
            selected: selected.min(catalog.len() - 1),
            catalog,
            preview: None,
        }
    }
}

/// Shows the operation choice, its settings and a preview; Apply runs it on the image.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Geometry) -> Outcome {
    ui.set_width(520.0);
    let mut changed = false;
    egui::ComboBox::from_id_salt("geometry-choice")
        .width(260.0)
        .selected_text(state.catalog[state.selected].name())
        .show_ui(ui, |ui| {
            for (index, operation) in state.catalog.iter().enumerate() {
                changed |= ui.selectable_value(&mut state.selected, index, operation.name()).changed();
            }
        });
    ui.add_space(4.0);
    let mut straighten = false;
    changed |= state.catalog[state.selected].controls(ui, &mut straighten);
    if straighten {
        app.edits.geometry = state.catalog.clone();
        app.start_straighten();
        return Outcome::Close;
    }
    if changed || state.preview.is_none() {
        let pixels = state.catalog[state.selected].scaled(state.factor).apply(&state.thumbnail);
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        );
        state.preview = Some(ui.ctx().load_texture("geometry-preview", color, egui::TextureOptions::LINEAR));
    }
    if let Some(preview) = &state.preview {
        let size = preview.size_vec2();
        let fit = (480.0 / size.x).min(320.0 / size.y).min(1.0);
        ui.add_space(4.0);
        ui.image((preview.id(), size * fit));
    }
    if ui.button(t("Apply")).clicked() {
        let operation = state.catalog[state.selected];
        app.edits.geometry = state.catalog.clone();
        app.start_pixel_edit(move |image| Ok(operation.apply(image)));
        return Outcome::Close;
    }
    Outcome::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_runs_and_scales_for_the_preview() {
        let image = RgbaImage::from_pixel(40, 30, image::Rgba([90, 120, 150, 255]));
        for operation in Operation::catalog() {
            assert!(operation.apply(&image).width() > 0);
            assert!(operation.scaled(0.25).apply(&image).width() > 0);
        }
        let frame = Operation::catalog()[2].scaled(0.5);
        let Operation::Frame { layers, .. } = frame else { panic!() };
        assert_eq!(layers[0].width, 2);
        let catalog = Operation::catalog();
        assert!(matches!(catalog[ROTATION], Operation::Rotate(_)));
        assert!(matches!(catalog[SKEW], Operation::Skew { .. }));
        assert!(matches!(catalog[FRAME], Operation::Frame { .. }));
        assert!(matches!(catalog[MASK], Operation::Mask { .. }));
        assert!(matches!(catalog[SHADOW], Operation::Shadow { .. }));
        assert!(matches!(catalog[TILE], Operation::Tile { .. }));
    }
}
