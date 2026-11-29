//! The in-app Save dialog.

use super::{Dialog, Outcome};
use crate::{app::App, backend::Format, i18n::t, save_dialog};
use eframe::egui;

/// State of the Save dialog.
pub(crate) struct SaveAs {
    pub(crate) format: Format,
    pub(crate) quality: u8,
    pub(crate) preserve_metadata: bool,
}

/// Exports the image in the chosen format, or switches to the save-in-original-format dialog.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut SaveAs) -> Outcome {
    let SaveAs { format, quality, preserve_metadata } = state;
    let mut outcome = Outcome::Keep;
    ui.set_width(430.0);
    ui.label(t("Formato"));
    ui.horizontal(|ui| {
        ui.radio_value(format, Format::Jpeg, "JPG");
        ui.radio_value(format, Format::Png, "PNG");
        ui.radio_value(format, Format::Webp, "WebP");
        ui.radio_value(format, Format::Jxl, "JPEG XL");
    });
    if *format != Format::Png {
        egui::ComboBox::from_label(t("Qualidade"))
            .selected_text(save_dialog::quality_label(*quality))
            .show_ui(ui, |ui| {
                for preset in save_dialog::QUALITY_PRESETS {
                    ui.selectable_value(quality, preset, save_dialog::quality_label(preset));
                }
            });
    }
    ui.separator();
    if app.document.path.is_some() || app.document.book.is_some() {
        ui.checkbox(preserve_metadata, t("Preservar metadados"));
    }
    if ui.button(t("Salvar")).clicked() {
        let quality = (*format != Format::Png).then_some(*quality);
        if app.export_dialog_with_metadata(*format, *preserve_metadata, quality) {
            app.settings.remember_save(*format, quality);
        }
        outcome = Outcome::Close;
    }
    if let Some(path) = app.document.path.clone() {
        if ui.button(t("Salvar no formato original")).clicked() {
            app.feedback.dialog = Some(Dialog::SaveOriginal(path));
            outcome = Outcome::Close;
        }
    }
    outcome
}
