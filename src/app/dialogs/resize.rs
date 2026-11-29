//! The resize dialog (Ctrl+R).

use super::Outcome;
use crate::{app::App, error::Error, i18n::t};
use eframe::egui;

/// State of the resize dialog.
pub(crate) struct Resize {
    pub(crate) width: String,
    pub(crate) height: String,
    /// Keep the aspect ratio while typing.
    pub(crate) locked: bool,
}

/// Resizes the image to the typed dimensions.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Resize) -> Outcome {
    let Resize { width: w, height: h, locked } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    let (ow, oh) = app.dimensions();
    let mut width_changed = false;
    let mut height_changed = false;
    ui.horizontal(|ui| {
        ui.label(t("Largura"));
        width_changed = ui.add(egui::TextEdit::singleline(w).desired_width(90.0)).changed();
        ui.label(t("Altura"));
        height_changed = ui.add(egui::TextEdit::singleline(h).desired_width(90.0)).changed();
    });
    ui.checkbox(locked, t("Manter proporção"));
    let parse = |s: &str| s.trim().parse::<u32>().ok().filter(|n| (1..=30000).contains(n));
    if *locked {
        if width_changed {
            if let Some(n) = parse(w) {
                *h = ((n as f64 * oh as f64 / ow as f64).round().max(1.0) as u32).to_string();
            }
        } else if height_changed {
            if let Some(n) = parse(h) {
                *w = ((n as f64 * ow as f64 / oh as f64).round().max(1.0) as u32).to_string();
            }
        }
    }
    let dimensions = parse(w).zip(parse(h));
    if ui.add_enabled(dimensions.is_some(), egui::Button::new(t("Aplicar"))).clicked() {
        if let Some((w, h)) = dimensions {
            if w as u64 * h as u64 > 100_000_000 {
                app.fail(Error::Message("Limite desta versão: 100 megapixels."));
            } else {
                app.edit(ctx, |im| image::imageops::resize(im, w, h, image::imageops::FilterType::Lanczos3));
                outcome = Outcome::Close;
            }
        }
    }
    outcome
}
