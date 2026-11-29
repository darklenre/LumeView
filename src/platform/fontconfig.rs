//! Font lookup through the `fc-match` command line tool of fontconfig.
use std::path::PathBuf;

/// A font file chosen by fontconfig.
#[derive(Debug, PartialEq, Eq)]
pub struct FontMatch {
    pub family: String,
    pub path: PathBuf,
    /// Face number inside a font collection.
    pub index: u32,
    /// Language codes the font covers, empty when fontconfig reports none.
    pub langs: Vec<String>,
}

impl FontMatch {
    /// Whether the font covers the language (fc-match always returns some font, covering or not).
    pub fn covers(&self, lang: &str) -> bool {
        self.langs.iter().any(|l| l == lang)
    }
}

/// Best match for a fontconfig pattern such as `sans-serif` or `:lang=ja`. `None` when
/// fontconfig is missing or the match is not a loadable `.ttf`, `.otf` or `.ttc` file.
pub fn best_match(pattern: &str) -> Option<FontMatch> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}\n%{file}\n%{index}\n%{lang}", pattern])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse(&String::from_utf8_lossy(&output.stdout))
}

fn parse(output: &str) -> Option<FontMatch> {
    let mut lines = output.lines();
    let family = lines.next()?.trim().to_owned();
    let path = PathBuf::from(lines.next()?.trim());
    let index = lines.next()?.trim().parse().ok()?;
    let langs = lines
        .next()
        .map(|line| line.split('|').filter(|l| !l.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
    let loadable = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["ttf", "otf", "ttc"].contains(&e.to_ascii_lowercase().as_str()));
    (loadable && path.is_file()).then_some(FontMatch { family, path, index, langs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_font(extension: &str) -> PathBuf {
        let file = std::env::current_exe().unwrap().with_extension(extension);
        std::fs::write(&file, b"").unwrap();
        file
    }

    #[test]
    fn parse_reads_all_fields() {
        let file = temp_font("ttc");
        let text = format!("Noto Sans CJK JP\n{}\n2\nen|ja|ko", file.display());
        let font = parse(&text).unwrap();
        assert_eq!(font.family, "Noto Sans CJK JP");
        assert_eq!(font.path, file);
        assert_eq!(font.index, 2);
        assert_eq!(font.langs, ["en", "ja", "ko"]);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn parse_accepts_empty_lang_set() {
        let file = temp_font("otf");
        for text in [format!("Symbol\n{}\n0\n", file.display()), format!("Symbol\n{}\n0", file.display())] {
            let font = parse(&text).unwrap();
            assert_eq!(font.family, "Symbol");
            assert!(font.langs.is_empty());
        }
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn parse_rejects_unloadable_extensions() {
        let file = temp_font("pcf");
        assert!(parse(&format!("Fixed\n{}\n0\nen", file.display())).is_none());
        assert!(parse("Missing\n/no/such.ttf\n0\nen").is_none());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn match_must_cover_the_language() {
        let font = FontMatch {
            family: "F".into(),
            path: PathBuf::new(),
            index: 0,
            langs: vec!["en".into(), "ja".into()],
        };
        assert!(font.covers("ja"));
        assert!(!font.covers("ko"));
    }
}
