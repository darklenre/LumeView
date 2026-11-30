//! Fallback fonts for the interface. egui's built-in fonts have no CJK glyphs, so without a
//! fallback Chinese, Japanese and Korean text (common in AI prompts) is drawn as boxes. A bundled
//! Japanese font covers the Japanese interface on every system; covering system fonts follow it.
//! Both are added after the built-in fonts, so Latin text is unchanged.
use eframe::egui;
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

/// Japanese font with the glyphs of the Japanese interface (licence in THIRD_PARTY_LICENSES.txt).
const JAPANESE_FONT: &[u8] = include_bytes!("../assets/fonts/lumeview-japanese.ttf");

fn fallback(name: &str, data: egui::FontData) -> FontInsert {
    let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
        .into_iter()
        .map(|family| InsertFontFamily { family, priority: FontPriority::Lowest })
        .collect();
    FontInsert::new(name, data, families)
}

/// Adds the bundled Japanese font, then looks the system fallback fonts up and reads them off the
/// UI thread; egui applies them at the start of the next frame, so the window opens without
/// waiting for fontconfig.
pub fn install(ctx: &egui::Context) {
    ctx.add_font(fallback("lumeview-japanese", egui::FontData::from_static(JAPANESE_FONT)));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for (number, (path, face)) in crate::platform::fallback_ui_fonts().into_iter().enumerate() {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let data = egui::FontData { font: bytes.into(), index: face, tweak: Default::default() };
            ctx.add_font(fallback(&format!("system-cjk-{number}"), data));
        }
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::JAPANESE_FONT;

    #[test]
    fn bundled_font_covers_the_japanese_interface() {
        use ab_glyph::{Font, FontRef};
        let font = FontRef::try_from_slice(JAPANESE_FONT).unwrap();
        let table: std::collections::HashMap<String, std::collections::HashMap<String, String>> =
            serde_json::from_str(include_str!("i18n/translations.json")).unwrap();
        let japanese = table.values().flat_map(|entry| entry["ja"].chars()).chain("日本語を書き出し".chars());
        for character in japanese.filter(|c| matches!(*c as u32, 0x3000..=0x9fff | 0xff00..=0xffef)) {
            assert_ne!(font.glyph_id(character).0, 0, "missing Japanese interface glyph {character}");
        }
    }

    #[test]
    fn installed_fallback_fonts_parse_as_fonts() {
        for (path, index) in crate::platform::fallback_ui_fonts() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).is_ok(), "{}", path.display());
        }
    }
}
