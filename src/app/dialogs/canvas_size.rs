//! The canvas size dialog: grows or crops the image around an anchor.

use super::Outcome;
use crate::{app::App, canvas_size};
use eframe::egui;

/// Shows the dialog; Apply resizes the canvas in the background, as an undoable edit.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut canvas_size::Dialog) -> Outcome {
    match state.ui(ui) {
        Some(canvas_size::Action::Apply(change)) => {
            app.start_pixel_edit(move |source| change.apply(source));
            Outcome::Close
        }
        Some(canvas_size::Action::Cancel) => Outcome::Close,
        None => Outcome::Keep,
    }
}
