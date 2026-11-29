//! The external-tool dependencies dialog.

use super::Outcome;
use crate::{backend, i18n::t};
use eframe::egui;

/// Lists where ImageMagick and jpegtran are resolved from.
pub(super) fn show(ui: &mut egui::Ui) -> Outcome {
    ui.label(t("JPEG/WebP são abertos diretamente. ImageMagick atende formatos adicionais e exportação sob demanda. jpegtran realiza recorte e rotação JPEG sem recompressão."));
    ui.label(format!("magick: {}", backend::tool("magick").display()));
    ui.label(format!("jpegtran: {}", backend::tool("jpegtran").display()));
    ui.label(t("Linux: instale ImageMagick 7 com suporte AVIF/WebP e libjpeg-turbo. Variáveis LUMEVIEW_MAGICK e LUMEVIEW_JPEGTRAN permitem indicar os executáveis."));
    Outcome::Keep
}
