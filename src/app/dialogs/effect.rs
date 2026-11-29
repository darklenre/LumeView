//! The adjustable effect dialog.

use super::Outcome;
use crate::{app::App, effects};
use eframe::egui;

/// Shows the sliders of an adjustable effect and applies it on confirmation.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, adjustment: &mut effects::Adjustment) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.set_width(380.0);
    if adjustment.ui(ui) {
        app.apply_effect(adjustment.effect);
        outcome = Outcome::Close;
    }
    outcome
}
