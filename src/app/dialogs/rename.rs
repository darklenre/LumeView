//! The rename dialog (F2).

use super::Outcome;
use crate::{app::App, i18n::t};
use eframe::egui::{self, Key};

/// State of the rename dialog.
pub(crate) struct Rename {
    pub(crate) name: String,
    pub(crate) extension: String,
    /// Focus the name field and select its text on the next frame.
    pub(crate) focus: bool,
}

/// Renames the current file to the typed name and extension.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Rename) -> Outcome {
    let Rename { name, extension, focus } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    ui.label(t("New name:"));
    let r = ui.add(egui::TextEdit::singleline(name).desired_width(400.0));
    if *focus {
        r.request_focus();
        let mut state = egui::TextEdit::load_state(ctx, r.id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(name.chars().count()),
        )));
        state.store(ctx, r.id);
        *focus = false;
    }
    ui.label(t("Extension:"));
    ui.add(egui::TextEdit::singleline(extension).desired_width(100.0));
    ui.small(t("Changing the extension does not convert the image format."));
    if ui.button(t("Rename")).clicked() || ctx.input(|i| i.key_pressed(Key::Enter)) {
        let extension = extension.trim().trim_start_matches('.');
        let filename = if extension.is_empty() { name.clone() } else { format!("{name}.{extension}") };
        app.rename(&filename);
        outcome = Outcome::Close;
    }
    outcome
}
