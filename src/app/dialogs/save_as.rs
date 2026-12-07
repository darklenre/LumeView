//! The in-app Save dialog: the format, its quality and options, metadata and the file date.

use super::{Dialog, Outcome};
use crate::{
    app::{messages::Message, settings::SaveProfile, App},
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
    /// The name typed for a new profile.
    profile_name: String,
    /// The estimated quality of the original JPEG.
    original_quality: Option<u8>,
    /// The JPEG size at a quality and grayscale setting, once computed, and the setting being
    /// computed.
    pub(crate) estimate: Option<((u8, bool), u64)>,
    pub(crate) estimating: Option<(u8, bool)>,
}

impl SaveAs {
    pub(crate) fn new(format: Format, quality: u8, original: Option<&std::path::Path>) -> Self {
        let original_quality =
            original.and_then(|p| std::fs::read(p).ok()).and_then(|d| crate::jpeg_meta::estimate_quality(&d));
        Self {
            format,
            quality,
            preserve_metadata: false,
            profile_name: String::new(),
            original_quality,
            estimate: None,
            estimating: None,
        }
    }
}

/// The size in bytes of `pixels` (flattened on white) as a JPEG at `quality`.
pub(crate) fn jpeg_size(pixels: &image::RgbaImage, quality: u8, grayscale: bool) -> u64 {
    let rgb = image::DynamicImage::ImageRgba8(pixels.clone()).to_rgb8();
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.max(1));
    let result = if grayscale {
        encoder.encode_image(&image::DynamicImage::ImageRgb8(rgb).to_luma8())
    } else {
        encoder.encode_image(&rgb)
    };
    result.map_or(0, |()| out.len() as u64)
}

/// The profile chooser: loading a profile sets the format and its options; the current options
/// can be stored under a name or a stored profile removed.
fn profiles(app: &mut App, ui: &mut egui::Ui, state: &mut SaveAs) {
    ui.horizontal(|ui| {
        ui.label(t("Profile"));
        let mut chosen = None;
        egui::ComboBox::from_id_salt("save-profile").selected_text("…").show_ui(ui, |ui| {
            for (index, profile) in app.settings.save_profiles.iter().enumerate() {
                if ui.selectable_label(false, &profile.name).clicked() {
                    chosen = Some(index);
                }
            }
        });
        if let Some(profile) = chosen.map(|i| app.settings.save_profiles[i].clone()) {
            state.format = profile.format;
            state.quality = profile.encoding.quality;
            app.settings.encoding = profile.encoding;
            state.profile_name = profile.name;
        }
        ui.add(egui::TextEdit::singleline(&mut state.profile_name).desired_width(140.0).hint_text(t("Name")));
        let name = state.profile_name.trim().to_owned();
        if ui.add_enabled(!name.is_empty(), egui::Button::new(t("Save profile"))).clicked() {
            let profile = SaveProfile {
                name: name.clone(),
                format: state.format,
                encoding: crate::backend::Encoding { quality: state.quality, ..app.settings.encoding },
            };
            let profiles = &mut app.settings.save_profiles;
            match profiles.iter_mut().find(|p| p.name == name) {
                Some(existing) => *existing = profile,
                None => profiles.push(profile),
            }
        }
        let exists = app.settings.save_profiles.iter().any(|p| p.name == name);
        if ui.add_enabled(exists, egui::Button::new(t("Delete profile"))).clicked() {
            app.settings.save_profiles.retain(|p| p.name != name);
        }
    });
}

/// The estimated JPEG file size, computed in the background when the quality changes.
fn size_estimate(app: &mut App, ui: &mut egui::Ui, state: &mut SaveAs) {
    let key = (state.quality, app.settings.encoding.grayscale);
    match state.estimate.filter(|(k, _)| *k == key) {
        Some((_, bytes)) => {
            ui.small(format!("{}: {:.0} KB", t("Estimated size"), bytes as f64 / 1024.0));
        }
        None => {
            ui.small(format!("{}: …", t("Estimated size")));
            if state.estimating != Some(key) {
                if let Some(pixels) = app.document.image.clone() {
                    state.estimating = Some(key);
                    app.background
                        .jobs
                        .spawn(move || Message::SizeEstimate(key, jpeg_size(&pixels, key.0, key.1)));
                }
            }
        }
    }
}

/// Formats whose metadata LumeView can carry over from the original.
fn keeps_metadata(format: Format) -> bool {
    matches!(format, Format::Jpeg | Format::Png | Format::Webp | Format::Jxl)
}

/// Saves the image in the chosen format, or switches to the save-in-original-format dialog.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut SaveAs) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.set_width(460.0);
    profiles(app, ui, state);
    ui.horizontal(|ui| {
        ui.label(t("Format"));
        egui::ComboBox::from_id_salt("save-format").selected_text(state.format.name()).show_ui(ui, |ui| {
            for option in Format::ALL {
                ui.selectable_value(&mut state.format, option, option.name());
            }
        });
    });
    if !matches!(state.format, Format::Jpeg | Format::Png | Format::Webp) {
        ui.small(t("This format is written with ImageMagick."));
    }
    if state.format.has_quality() {
        egui::ComboBox::from_label(t("Quality"))
            .selected_text(save_dialog::quality_label(state.quality))
            .show_ui(ui, |ui| {
                for preset in save_dialog::QUALITY_PRESETS {
                    ui.selectable_value(&mut state.quality, preset, save_dialog::quality_label(preset));
                }
            });
    }
    if state.format == Format::Jpeg {
        size_estimate(app, ui, state);
        if let Some(original) = state.original_quality {
            ui.small(format!("{}: {original}", t("JPEG quality of the original (estimated)")));
        }
    }
    let SaveAs { format, quality, preserve_metadata, .. } = state;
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
            transparent_color(ui, encoding);
        }
        Format::Gif => {
            ui.checkbox(&mut encoding.interlace, t("Interlaced"));
            transparent_color(ui, encoding);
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

/// The colour saved as transparent, when chosen.
fn transparent_color(ui: &mut egui::Ui, encoding: &mut crate::backend::Encoding) {
    ui.horizontal(|ui| {
        let mut on = encoding.transparent.is_some();
        if ui.checkbox(&mut on, t("Save this color as transparent")).changed() {
            encoding.transparent = on.then_some([255, 255, 255]);
        }
        if let Some(color) = &mut encoding.transparent {
            crate::preferences::color_swatch(ui, &t("Transparent color"), color);
        }
    });
}
