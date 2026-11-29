//! Fallback fonts for the interface. egui's built-in fonts have no CJK glyphs, so Chinese,
//! Japanese and Korean text (common in AI prompts) rendered as boxes. On Linux, fontconfig
//! supplies a covering system font, added after the built-in fonts so Latin text is unchanged.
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
/// really cover the language (fc-match always returns something) and skipping duplicates.
#[cfg(not(windows))]
fn cjk_fonts() -> Vec<(std::path::PathBuf, u32)> {
    let mut fonts: Vec<(std::path::PathBuf, u32)> = Vec::new();
    for lang in ["ja", "zh-cn", "ko"] {
        let Ok(output) = std::process::Command::new("fc-match")
            .args(["-f", "%{file}\n%{index}\n%{lang}", &format!(":lang={lang}")])
            .output()
        else {
            break;
        };
        if let Some(font) = parse_match(&String::from_utf8_lossy(&output.stdout), lang) {
            if !fonts.contains(&font) {
                fonts.push(font);
            }
        }
    }
    fonts
}

#[cfg(not(windows))]
fn parse_match(text: &str, lang: &str) -> Option<(std::path::PathBuf, u32)> {
    let mut lines = text.lines();
    let file = std::path::PathBuf::from(lines.next()?.trim());
    let index = lines.next()?.trim().parse().ok()?;
    let covers = lines.next()?.split('|').any(|l| l == lang);
    let loadable = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["ttf", "otf", "ttc"].contains(&e.to_ascii_lowercase().as_str()));
    (covers && loadable && file.is_file()).then_some((file, index))
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    #[test]
    fn match_must_cover_the_language() {
        let file = std::env::current_exe().unwrap().with_extension("ttc");
        std::fs::write(&file, b"").unwrap();
        let text = |langs: &str| format!("{}\n2\n{langs}", file.display());
        assert_eq!(parse_match(&text("en|ja|ko"), "ja"), Some((file.clone(), 2)));
        assert_eq!(parse_match(&text("en|fr"), "ja"), None);
        assert_eq!(parse_match("/no/such.ttf\n0\nja", "ja"), None);
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn installed_cjk_fonts_parse_as_fonts() {
        for (path, index) in cjk_fonts() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(ab_glyph::FontRef::try_from_slice_and_index(&bytes, index).is_ok(), "{}", path.display());
        }
    }
}
