//! The search-in-folder dialog (Ctrl+F).

use super::Outcome;
use crate::{app::App, i18n::t};
use eframe::egui;

/// Filters the folder by file name and navigates to the clicked match.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, query: &mut String) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.set_width(480.0);
    ui.add(
        egui::TextEdit::singleline(query)
            .desired_width(f32::INFINITY)
            .hint_text(t("Parte do nome do arquivo")),
    );
    let q = query.to_lowercase();
    let matches: Vec<_> = app
        .document
        .files
        .iter()
        .enumerate()
        .filter(|(_, p)| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase().contains(&q))
        .map(|(n, p)| (n, p.file_name().unwrap_or_default().to_string_lossy().into_owned()))
        .collect();
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for (n, name) in matches {
            if ui.add_sized([ui.available_width(), 30.0], egui::Button::new(name)).clicked() {
                app.navigate(n as isize - app.document.index as isize);
                outcome = Outcome::Close;
            }
        }
    });
    outcome
}
