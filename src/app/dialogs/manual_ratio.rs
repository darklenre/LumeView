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
    let parsed = parse_ratio(width, height);
    let apply = ui.add_enabled(parsed.is_some(), egui::Button::new(t("Aplicar"))).clicked()
        || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    if let Some((w, h)) = parsed.filter(|_| apply) {
        app.settings.manual_ratio = [w, h];
        app.begin_crop(Some(w / h), *lossless);
        outcome = Outcome::Close;
    }
    outcome
}

/// The typed `width` and `height` of a ratio, with a comma or a point as the decimal separator, when
/// both are positive and finite and so is their quotient.
fn parse_ratio(width: &str, height: &str) -> Option<(f32, f32)> {
    width
        .trim()
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .zip(height.trim().replace(',', ".").parse::<f32>().ok())
        .filter(|(w, h)| {
            w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0 && (w / h).is_finite() && w / h > 0.0
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_accepts_both_decimal_separators() {
        assert_eq!(parse_ratio("16", "9"), Some((16.0, 9.0)));
        assert_eq!(parse_ratio(" 2,35 ", "1"), Some((2.35, 1.0)));
        assert_eq!(parse_ratio("1.5", "1,5"), Some((1.5, 1.5)));
    }

    #[test]
    fn ratio_rejects_empty_zero_negative_and_unbounded_values() {
        for (w, h) in
            [("", "9"), ("16", "x"), ("0", "9"), ("16", "0"), ("-4", "3"), ("inf", "1"), ("NaN", "1")]
        {
            assert_eq!(parse_ratio(w, h), None);
        }
        assert_eq!(parse_ratio("3e38", "1e-38"), None);
        assert_eq!(parse_ratio("1e-38", "3e38"), None);
    }
}
