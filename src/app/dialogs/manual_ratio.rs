//! The manual crop ratio dialog.

use super::Outcome;
use crate::{app::App, i18n::t, icons};
use eframe::egui::{self, Key};

/// State of the manual crop ratio dialog.
pub(crate) struct ManualRatio {
    pub(crate) width: String,
    pub(crate) height: String,
    /// Start a lossless JPEG crop instead of a regular one.
    pub(crate) lossless: bool,
}

/// Starts a crop with the typed width-to-height ratio.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut ManualRatio) -> Outcome {
    let ManualRatio { width, height, lossless } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    ui.set_width(420.0);
    ui.label(t("Proporção largura : altura"));
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(width).desired_width(100.0));
        if icons::invert_ratio_button(ui).clicked() {
            std::mem::swap(width, height);
        }
        ui.add(egui::TextEdit::singleline(height).desired_width(100.0));
    });
    let parsed = width
        .trim()
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .zip(height.trim().replace(',', ".").parse::<f32>().ok())
        .filter(|(w, h)| {
            w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0 && (w / h).is_finite() && w / h > 0.0
        });
    let apply = ui.add_enabled(parsed.is_some(), egui::Button::new(t("Aplicar"))).clicked()
        || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    if let Some((w, h)) = parsed.filter(|_| apply) {
        app.settings.manual_ratio = [w, h];
        app.begin_crop(Some(w / h), *lossless);
        outcome = Outcome::Close;
    }
    outcome
}
