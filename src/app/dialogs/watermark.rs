//! The Insert watermark image dialog: an image (a PNG with transparency, typically) placed in a
//! corner, on an edge or in the centre, scaled and made partly transparent, with a preview.

use super::Outcome;
use crate::{app::App, error::Error, geometry, i18n::t};
use eframe::egui;
use image::RgbaImage;
use std::{path::PathBuf, sync::Arc};

/// State of the watermark dialog.
pub(crate) struct Watermark {
    mark: Option<(PathBuf, Arc<RgbaImage>)>,
    anchor: [u32; 2],
    offset: (u32, u32),
    scale: f32,
    opacity: f32,
    thumbnail: RgbaImage,
    factor: f32,
    preview: Option<egui::TextureHandle>,
}

impl Watermark {
    pub(crate) fn new(image: &RgbaImage) -> Self {
        let thumbnail = image::imageops::thumbnail(image, 360, 260);
        Self {
            factor: thumbnail.width() as f32 / image.width().max(1) as f32,
            thumbnail,
            mark: None,
            anchor: [2, 2],
            offset: (20, 20),
            scale: 100.0,
            opacity: 60.0,
            preview: None,
        }
    }
}

/// Shows the dialog; Apply draws the watermark on the image.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Watermark) -> Outcome {
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui.button(t("Choose image")).clicked() {
            if let Some(path) = crate::platform::file_dialog()
                .add_filter(t("Images"), &["png", "webp", "jpg", "jpeg", "gif", "bmp", "tif", "tiff"])
                .pick_file()
            {
                match image::open(&path) {
                    Ok(image) => {
                        state.mark = Some((path, Arc::new(image.to_rgba8())));
                        changed = true;
                    }
                    Err(error) => app.fail(Error::Detailed {
                        message: "Could not open the image.",
                        detail: error.to_string(),
                    }),
                }
            }
        }
        match &state.mark {
            Some((path, mark)) => {
                ui.label(format!(
                    "{} · {} × {}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    mark.width(),
                    mark.height()
                ));
            }
            None => {
                ui.small(t("A PNG with transparency works best."));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Position"));
        egui::Grid::new("watermark-anchor").spacing([2.0, 2.0]).show(ui, |ui| {
            for y in 0..3 {
                for x in 0..3 {
                    if ui
                        .add_sized([24.0, 20.0], egui::Button::new("").selected(state.anchor == [x, y]))
                        .clicked()
                    {
                        state.anchor = [x, y];
                        changed = true;
                    }
                }
                ui.end_row();
            }
        });
        ui.vertical(|ui| {
            changed |= ui
                .add(
                    egui::Slider::new(&mut state.offset.0, 0..=500)
                        .suffix(" px")
                        .text(t("Horizontal margin")),
                )
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut state.offset.1, 0..=500).suffix(" px").text(t("Vertical margin")))
                .changed();
        });
    });
    changed |= ui.add(egui::Slider::new(&mut state.scale, 5.0..=400.0).suffix("%").text(t("Size"))).changed();
    changed |=
        ui.add(egui::Slider::new(&mut state.opacity, 5.0..=100.0).suffix("%").text(t("Opacity"))).changed();
    if let Some((_, mark)) = &state.mark {
        if changed || state.preview.is_none() {
            let factor = state.factor;
            let offset = ((state.offset.0 as f32 * factor) as u32, (state.offset.1 as f32 * factor) as u32);
            let pixels = geometry::watermark(
                &state.thumbnail,
                mark,
                state.anchor,
                offset,
                state.scale * factor,
                state.opacity,
            );
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [pixels.width() as usize, pixels.height() as usize],
                pixels.as_raw(),
            );
            state.preview =
                Some(ui.ctx().load_texture("watermark-preview", color, egui::TextureOptions::LINEAR));
        }
        if let Some(preview) = &state.preview {
            ui.image((preview.id(), preview.size_vec2()));
        }
    }
    if ui.add_enabled(state.mark.is_some(), egui::Button::new(t("Apply"))).clicked() {
        if let Some((_, mark)) = state.mark.clone() {
            let (anchor, offset, scale, opacity) = (state.anchor, state.offset, state.scale, state.opacity);
            app.start_pixel_edit(move |image| {
                Ok(geometry::watermark(image, &mark, anchor, offset, scale, opacity))
            });
            return Outcome::Close;
        }
    }
    Outcome::Keep
}
