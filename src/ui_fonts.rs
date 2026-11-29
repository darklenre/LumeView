//! Fallback fonts for the interface. egui's built-in fonts have no CJK glyphs, so without a
//! fallback Chinese, Japanese and Korean text (common in AI prompts) is drawn as boxes. The
//! platform supplies covering system fonts, added after the built-in fonts so Latin text is
//! unchanged.
use eframe::egui;

pub fn install(ctx: &egui::Context) {
    for (number, (path, face)) in crate::platform::fallback_ui_fonts().into_iter().enumerate() {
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
}

#[cfg(test)]
mod tests {
    #[test]
    fn installed_fallback_fonts_parse_as_fonts() {
        for (path, index) in crate::platform::fallback_ui_fonts() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).is_ok(), "{}", path.display());
        }
    }
}
