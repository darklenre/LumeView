//! The external-tool dependencies dialog.

use super::Outcome;
use crate::{backend, i18n::t};
use eframe::egui;

/// Lists where ImageMagick and jpegtran are resolved from.
pub(super) fn show(ui: &mut egui::Ui) -> Outcome {
    ui.label(t("JPEG and WebP open directly. ImageMagick handles additional formats and export on demand. jpegtran crops and rotates JPEG without recompression."));
    ui.label(format!("magick: {}", backend::tool("magick").display()));
    ui.label(format!("jpegtran: {}", backend::tool("jpegtran").display()));
    ui.label(t("Linux: install ImageMagick 7 with AVIF/WebP support and libjpeg-turbo. LUMEVIEW_MAGICK and LUMEVIEW_JPEGTRAN specify alternative executable paths."));
    Outcome::Keep
}
