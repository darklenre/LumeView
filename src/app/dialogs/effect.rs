//! The Effects dialog.

use super::Outcome;
use crate::{app::App, effects};
use eframe::egui;

/// Shows the effect choice, its settings and the preview; applies the effect on confirmation
/// and remembers the settings of every effect.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, adjustment: &mut effects::Adjustment) -> Outcome {
    ui.set_width(620.0);
    if adjustment.ui(ui) {
        app.edits.effects = adjustment.catalog().to_vec();
        app.apply_effect(adjustment.effect());
        return Outcome::Close;
    }
    Outcome::Keep
}
