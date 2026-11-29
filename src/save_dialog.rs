//! Save As choice and the quality presets shared by the in-app and the native Save dialogs.
use crate::backend::Format;
use std::path::PathBuf;
pub struct Choice {
    pub path: PathBuf,
    pub format: Format,
    pub quality: Option<u8>,
    pub preserve_metadata: bool,
}

pub const QUALITY_PRESETS: [u8; 5] = [90, 80, 75, 60, 100];
pub const DEFAULT_QUALITY: u8 = 80;

pub fn quality_label(quality: u8) -> String {
    match quality {
        100 => format!("100% · {}", crate::i18n::t("Sem perdas (WebP / JPEG XL)")),
        value => format!("{value}%"),
    }
}
