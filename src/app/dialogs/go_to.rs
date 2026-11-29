//! The go-to-image dialog.

use super::Outcome;
use crate::{app::App, i18n::t};
use eframe::egui::{self, Key};

/// State of the go-to-image dialog.
pub(crate) struct GoTo {
    /// The typed one-based image number.
    pub(crate) number: String,
    /// Focus the text field on the next frame.
    pub(crate) focus: bool,
}

/// Navigates to the typed image number.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut GoTo) -> Outcome {
    let GoTo { number, focus } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    ui.set_width(340.0);
    ui.label(format!("{}: 1–{}", t("Número da imagem"), app.document.files.len()));
    let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    let response = ui.add(egui::TextEdit::singleline(number).desired_width(140.0));
    if *focus {
        response.request_focus();
        *focus = false;
    }
    let destination =
        number.trim().parse::<usize>().ok().filter(|n| *n >= 1 && *n <= app.document.files.len());
    if ui.add_enabled(destination.is_some(), egui::Button::new(t("Ir"))).clicked()
        || (enter && destination.is_some())
    {
        if let Some(destination) = destination {
            app.navigate(destination as isize - 1 - app.document.index as isize);
            outcome = Outcome::Close;
        }
    }
    outcome
}
