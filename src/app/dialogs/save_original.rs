//! The dialog that overwrites the current file in its own format.

use super::Outcome;
use crate::{
    app::{messages::Message, ui::widgets::dialog_file, App},
    i18n::t,
    image_details,
};
use eframe::egui;
use std::path::Path;

/// Confirms replacing `path` with the edited pixels and starts the save in the background.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, path: &Path) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.set_width(440.0);
    ui.label(t("Substituir o arquivo atual pelas alterações?"));
    dialog_file(ui, path);
    ui.small(t("O formato real será mantido. Formatos com perdas serão recomprimidos e os metadados serão removidos."));
    if ui.button(t("Salvar")).clicked() {
        if let Some(pixels) = app.document.image.clone() {
            let path = path.to_path_buf();
            let quality =
                match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
                    Some("webp") => app.settings.webp_quality,
                    Some("jxl") => app.settings.jxl_quality,
                    _ => app.settings.jpeg_quality,
                };
            app.background.busy = true;
            app.background.saves.begin();
            app.background.jobs.spawn(move || {
                let result = image_details::save_original(&pixels, &path, quality);
                Message::Saved(path, result)
            });
        }
        outcome = Outcome::Close;
    }
    outcome
}
