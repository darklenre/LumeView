//! Fallback fonts for the interface. egui's built-in fonts have no CJK glyphs, so Chinese,
//! Japanese and Korean text (common in AI prompts) rendered as boxes. On Linux, fontconfig
//! supplies a covering system font, added after the built-in fonts so Latin text is unchanged.
#[cfg(not(windows))]
use crate::platform::fontconfig;
use eframe::egui;

pub fn install(ctx: &egui::Context) {
    #[cfg(not(windows))]
    for (number, (path, face)) in cjk_fonts().into_iter().enumerate() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
        let data = egui::FontData { font: bytes.into(), index: face, tweak: Default::default() };
        let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
            .into_iter()
            .map(|family| InsertFontFamily { family, priority: FontPriority::Lowest })
            .collect();
        ctx.add_font(FontInsert::new(&format!("system-cjk-{number}"), data, families));
    }
    #[cfg(windows)]
    let _ = ctx;
}

/// Best fontconfig match for Japanese, Simplified Chinese and Korean, keeping only fonts that
/// really cover the language and skipping duplicates.
#[cfg(not(windows))]
fn cjk_fonts() -> Vec<(std::path::PathBuf, u32)> {
    let mut fonts: Vec<(std::path::PathBuf, u32)> = Vec::new();
    for lang in ["ja", "zh-cn", "ko"] {
        if let Some(font) = fontconfig::best_match(&format!(":lang={lang}")).filter(|f| f.covers(lang)) {
            let face = (font.path, font.index);
            if !fonts.contains(&face) {
                fonts.push(face);
            }
        }
    }
    fonts
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    #[test]
    fn installed_cjk_fonts_parse_as_fonts() {
        for (path, index) in cjk_fonts() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).is_ok(), "{}", path.display());
        }
    }
}
