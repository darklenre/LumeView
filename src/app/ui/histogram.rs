//! The Histogram window (Shift+H): red, green, blue and luminance distributions of the image or
//! of the selection, with their means. It stays open beside the image and follows it.

use crate::{app::App, colors, i18n::t};
use eframe::egui::{self, Color32, Pos2, Stroke};
use std::sync::Arc;

/// The histogram shown and the image and selection it was computed for.
pub(crate) struct HistogramCache {
    image: std::sync::Weak<image::RgbaImage>,
    crop: Option<crate::model::Crop>,
    counts: [[u32; 256]; 4],
}

impl App {
    /// Shows the Histogram window while it is open.
    pub(crate) fn histogram_window(&mut self, ctx: &egui::Context) {
        if !self.chrome.histogram {
            return;
        }
        let Some(image) = self.document.image.clone() else {
            return;
        };
        let crop = self.edits.selection;
        let stale = self.chrome.histogram_cache.as_ref().is_none_or(|cache| {
            cache.crop != crop || !cache.image.upgrade().is_some_and(|cached| Arc::ptr_eq(&cached, &image))
        });
        if stale {
            self.chrome.histogram_cache = Some(HistogramCache {
                image: Arc::downgrade(&image),
                crop,
                counts: colors::histogram(&image, crop),
            });
        }
        let Some(cache) = &self.chrome.histogram_cache else {
            return;
        };
        let mut open = true;
        egui::Window::new(t("Histogram"))
            .open(&mut open)
            .resizable(false)
            .default_width(300.0)
            .default_pos(ctx.screen_rect().right_top() + egui::vec2(-340.0, 70.0))
            .show(ctx, |ui| {
                if crop.is_some() {
                    ui.small(t("Selection only"));
                }
                let channels = [
                    (t("Red"), Color32::from_rgb(230, 70, 60)),
                    (t("Green"), Color32::from_rgb(70, 190, 80)),
                    (t("Blue"), Color32::from_rgb(70, 120, 235)),
                    (t("Luminance"), ui.visuals().text_color()),
                ];
                let (rect, _) = ui.allocate_exact_size(egui::vec2(300.0, 140.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
                let peak =
                    cache.counts.iter().flat_map(|c| c.iter()).copied().max().unwrap_or(1).max(1) as f32;
                for (counts, (_, color)) in cache.counts.iter().zip(&channels) {
                    let points: Vec<Pos2> = counts
                        .iter()
                        .enumerate()
                        .map(|(v, &n)| {
                            let x = rect.left() + v as f32 / 255.0 * rect.width();
                            // A square root keeps small counts visible beside a tall peak.
                            let y = rect.bottom() - (n as f32 / peak).sqrt() * (rect.height() - 4.0);
                            Pos2::new(x, y)
                        })
                        .collect();
                    ui.painter().add(egui::Shape::line(points, Stroke::new(1.2_f32, *color)));
                }
                ui.painter().rect_stroke(
                    rect,
                    2.0,
                    ui.visuals().widgets.noninteractive.bg_stroke,
                    egui::StrokeKind::Inside,
                );
                let mut summary = String::new();
                egui::Grid::new("histogram-means").show(ui, |ui| {
                    for (counts, (name, color)) in cache.counts.iter().zip(&channels) {
                        let mean = colors::mean(counts);
                        ui.colored_label(*color, name);
                        ui.label(format!("{} {mean:.1}", t("mean")));
                        ui.end_row();
                        summary.push_str(&format!("{name}\t{mean:.1}\n"));
                    }
                });
                if ui.button(t("Copy the means")).clicked() {
                    ui.ctx().copy_text(summary);
                }
            });
        if !open {
            self.chrome.histogram = false;
            self.chrome.histogram_cache = None;
        }
    }
}
