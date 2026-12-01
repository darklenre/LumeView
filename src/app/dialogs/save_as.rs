//! The in-app Save dialog: the format, its quality and options, metadata and the file date.

use super::{Dialog, Outcome};
use crate::{
    app::App,
    backend::{Format, TiffCompression},
    i18n::t,
    save_dialog,
};
use eframe::egui;

/// State of the Save dialog.
pub(crate) struct SaveAs {
    pub(crate) format: Format,
    pub(crate) quality: u8,
    pub(crate) preserve_metadata: bool,
}

/// Formats whose metadata LumeView can carry over from the original.
fn keeps_metadata(format: Format) -> bool {
    matches!(format, Format::Jpeg | Format::Png | Format::Webp | Format::Jxl)
}

/// Saves the image in the chosen format, or switches to the save-in-original-format dialog.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut SaveAs) -> Outcome {
    let SaveAs { format, quality, preserve_metadata } = state;
    let mut outcome = Outcome::Keep;
    ui.set_width(460.0);
    ui.horizontal(|ui| {
        ui.label(t("Format"));
        egui::ComboBox::from_id_salt("save-format").selected_text(format.name()).show_ui(ui, |ui| {
            for option in Format::ALL {
                ui.selectable_value(format, option, option.name());
            }
        });
    });
    if !matches!(format, Format::Jpeg | Format::Png | Format::Webp) {
        ui.small(t("This format is written with ImageMagick."));
    }
    if format.has_quality() {
        egui::ComboBox::from_label(t("Quality")).selected_text(save_dialog::quality_label(*quality)).show_ui(
            ui,
            |ui| {
                for preset in save_dialog::QUALITY_PRESETS {
                    ui.selectable_value(quality, preset, save_dialog::quality_label(preset));
                }
            },
        );
    }
    let encoding = &mut app.settings.encoding;
    match format {
        Format::Jpeg => {
            ui.checkbox(&mut encoding.progressive, t("Progressive"));
            ui.checkbox(&mut encoding.full_chroma, t("Full color resolution (no chroma subsampling)"));
            ui.horizontal(|ui| {
                let mut limit = encoding.target_kb.is_some();
                if ui.checkbox(&mut limit, t("Largest file size")).changed() {
                    encoding.target_kb = limit.then_some(500);
                }
                if let Some(kb) = &mut encoding.target_kb {
                    ui.add(egui::DragValue::new(kb).range(10..=100_000).suffix(" KB"));
                }
            });
        }
        Format::Png => {
            ui.add(egui::Slider::new(&mut encoding.png_level, 0..=9).text(t("Compression level")));
            ui.checkbox(&mut encoding.interlace, t("Interlaced"));
        }
        Format::Gif => {
            ui.checkbox(&mut encoding.interlace, t("Interlaced"));
            ui.small(t("GIF keeps at most 256 colors."));
        }
        Format::Tiff => {
            ui.horizontal(|ui| {
                ui.label(t("Compression"));
                for option in TiffCompression::ALL {
                    ui.radio_value(&mut encoding.tiff, option, t(option.name()));
                }
            });
        }
        Format::Ico => {
            ui.small(t("Icons are reduced to at most 256 × 256 pixels."));
        }
        _ => {}
    }
    ui.checkbox(&mut encoding.grayscale, t("Grayscale"));
    ui.separator();
    if (app.document.path.is_some() || app.document.book.is_some()) && keeps_metadata(*format) {
        ui.checkbox(preserve_metadata, t("Preserve metadata"));
    }
    if app.document.path.is_some() {
        ui.checkbox(&mut app.settings.keep_date, t("Keep the original file date"));
    }
    if ui.button(t("Save")).clicked() {
        let quality = format.has_quality().then_some(*quality);
        let encoding = crate::backend::Encoding { quality: quality.unwrap_or(100), ..app.settings.encoding };
        let preserve = *preserve_metadata && keeps_metadata(*format);
        if app.save_with_encoding(*format, preserve, encoding) {
            app.settings.remember_save(*format, quality);
        }
        outcome = Outcome::Close;
    }
    if let Some(path) = app.document.path.clone() {
        if ui.button(t("Save in original format")).clicked() {
            app.feedback.dialog = Some(Dialog::SaveOriginal(path));
            outcome = Outcome::Close;
        }
    }
    outcome
}
