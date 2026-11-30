//! The interface language and the translation of interface text. Text is written in Portuguese;
//! `translations.json` maps each Portuguese text to its English, Spanish, French, German, Italian
//! and Japanese versions.

use std::{cell::Cell, collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Language {
    #[default]
    Portuguese,
    English,
    Spanish,
    French,
    German,
    Italian,
    Japanese,
}

thread_local! { static LANGUAGE: Cell<Language> = const { Cell::new(Language::Portuguese) }; }
pub fn set_language(language: Language) {
    LANGUAGE.set(language);
}

fn language_for_locale(locale: &str) -> Language {
    match locale.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase().as_str() {
        "pt" => Language::Portuguese,
        "es" => Language::Spanish,
        "fr" => Language::French,
        "de" => Language::German,
        "it" => Language::Italian,
        "ja" => Language::Japanese,
        _ => Language::English,
    }
}

/// Local OS setting only: no network or telemetry. Saved preferences take precedence.
pub fn system_language() -> Language {
    crate::platform::system_locale().map(|locale| language_for_locale(&locale)).unwrap_or(Language::English)
}

#[cfg(test)]
mod locale_tests {
    use super::*;
    #[test]
    fn regional_languages_and_fallback() {
        assert!(language_for_locale("pt-BR") == Language::Portuguese);
        assert!(language_for_locale("pt-PT") == Language::Portuguese);
        assert!(language_for_locale("es-MX") == Language::Spanish);
        assert!(language_for_locale("fr-CA") == Language::French);
        assert!(language_for_locale("en-US") == Language::English);
        assert!(language_for_locale("ja-JP") == Language::Japanese);
        assert!(language_for_locale("de_AT") == Language::German);
        assert!(language_for_locale("de-DE") == Language::German);
        assert!(language_for_locale("nl-NL") == Language::English);
        assert!(language_for_locale("it_IT.UTF-8") == Language::Italian);
        assert!(language_for_locale("it-CH") == Language::Italian);
        assert!(language_for_locale("pt_BR.UTF-8") == Language::Portuguese);
        assert!(language_for_locale("fr_FR@euro") == Language::French);
    }
}

/// The versions of one Portuguese text in the other languages.
#[derive(serde::Deserialize)]
struct Entry {
    en: String,
    es: String,
    fr: String,
    de: String,
    it: String,
    ja: String,
}

/// `translations.json`, parsed on first use.
fn table() -> &'static HashMap<String, Entry> {
    static TABLE: OnceLock<HashMap<String, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("translations.json")).expect("Valid translations"))
}

/// `source` in `language`, if the table has `source`.
fn translate(source: &str, language: Language) -> Option<&str> {
    let entry = table().get(source)?;
    Some(match language {
        Language::Portuguese => source,
        Language::English => &entry.en,
        Language::Spanish => &entry.es,
        Language::French => &entry.fr,
        Language::German => &entry.de,
        Language::Italian => &entry.it,
        Language::Japanese => &entry.ja,
    })
}

/// `text` in the current language. A trailing `...` or `…` is dropped. Text missing from the
/// table goes through [`template`].
pub fn t(text: &str) -> String {
    let text = text.trim_end_matches("...").trim_end_matches('…');
    let language = LANGUAGE.get();
    if language == Language::Portuguese {
        return text.to_owned();
    }
    translate(text, language).map_or_else(|| template(text, language), str::to_owned)
}

/// Text assembled at run time around a fixed part: the part is looked up in the table and the
/// rest is kept. Text that matches no template comes back unchanged.
fn template(text: &str, language: Language) -> String {
    let part = |source| translate(source, language).unwrap_or(source);
    if let Some(rest) = text.strip_prefix("Exportar ") {
        // "Exportar WebP (Qld 80%)", "Exportar PNG (sem perdas)"; German and Japanese put the verb
        // after its object.
        let rest = rest.replace("Qld", part("Qld")).replace("sem perdas", part("sem perdas"));
        return match language {
            Language::German => format!("{rest} exportieren"),
            Language::Japanese => format!("{rest}を書き出し"),
            _ => format!("{} {rest}", part("Exportar")),
        };
    }
    if let Some(rest) = text.strip_prefix("Imagem salva: ") {
        // The notice after a lossless crop or rotation: "Imagem salva: photo_crop.jpg"
        return format!("{}: {rest}", part("Imagem salva"));
    }
    if let Some(rest) = text.strip_prefix("Convertendo ") {
        // The batch progress: "Convertendo 3/10"
        return format!("{} {rest}", part("Convertendo"));
    }
    if let Some(rest) = text.strip_prefix("Zoom manual") {
        return format!("{}{rest}", part("Zoom manual"));
    }
    // The selection size: "1920 × 1080 · JPEG sem perdas · proporção 1.7778"
    text.replace(" · JPEG sem perdas · proporção ", &format!(" · {} ", part("JPEG sem perdas · proporção")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_switch_and_quality_labels() {
        set_language(Language::English);
        assert_eq!(t("Exportar WebP (Qld 80%)…"), "Export WebP (Qlt 80%)");
        assert_eq!(t("5  Ajustar largura"), "5  Fit width");
        set_language(Language::Spanish);
        assert_eq!(t("Arquivo"), "Archivo");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "Exportar WebP (Cal. 80%)");
        assert_eq!(t("Imagem salva: photo_crop.jpg"), "Imagen guardada: photo_crop.jpg");
        set_language(Language::French);
        assert_eq!(t("Arquivo"), "Fichier");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "Exporter WebP (Qual. 80%)");
        assert_eq!(
            t("Não há uma imagem na área de transferência."),
            "Le presse-papiers ne contient aucune image."
        );
        for language in [Language::Spanish, Language::French] {
            let saved = serde_json::to_string(&language).unwrap();
            assert!(serde_json::from_str::<Language>(&saved).unwrap() == language);
        }
        assert_eq!(t("Excluir arquivo"), "Supprimer le fichier");
        assert_eq!(t("Imagens"), "Images");
        set_language(Language::English);
        for (source, english) in
            [("Renomear arquivo", "Rename file"), ("LumeView · Atalhos", "LumeView · Shortcuts")]
        {
            assert_eq!(t(source), english);
        }
        set_language(Language::Italian);
        assert_eq!(t("Arquivo"), "File");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "Esporta WebP (Qual. 80%)");
        assert_eq!(t("Imagem salva: photo_crop.jpg"), "Immagine salvata: photo_crop.jpg");
        assert_eq!(t("Não há uma imagem na área de transferência."), "Non ci sono immagini negli appunti.");
        assert_eq!(t("Pausar / continuar apresentação"), "Pausa / riprendi presentazione");
        assert_eq!(t("Shift + setas"), "Maiusc + frecce");
        assert_eq!(t("M ou V / C / G / T"), "M o V / C / G / T");
        assert_eq!(t("Imagem aberta"), "Immagine aperta");
        assert_eq!(t("Abrir imagem"), "Apri immagine");
        let saved = serde_json::to_string(&Language::Italian).unwrap();
        assert!(serde_json::from_str::<Language>(&saved).unwrap() == Language::Italian);
        set_language(Language::German);
        assert_eq!(t("Arquivo"), "Datei");
        assert_eq!(t("Tamanho da tela"), "Leinwandgröße");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "WebP (Qual. 80%) exportieren");
        set_language(Language::Japanese);
        assert_eq!(t("Arquivo"), "ファイル");
        assert_eq!(t("Tamanho da tela"), "カンバスサイズ");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "WebP (品質 80%)を書き出し");
        for language in [Language::German, Language::Japanese] {
            let saved = serde_json::to_string(&language).unwrap();
            assert!(serde_json::from_str::<Language>(&saved).unwrap() == language);
        }
        set_language(Language::Portuguese);
        assert_eq!(t("Arquivo"), "Arquivo");
    }

    /// The notice shown after a lossless crop or rotation: "Imagem salva: <file name>".
    #[test]
    fn lossless_save_notice_is_translated() {
        for (language, expected) in [
            (Language::Portuguese, "Imagem salva: photo_crop.jpg"),
            (Language::English, "Image saved: photo_crop.jpg"),
            (Language::Spanish, "Imagen guardada: photo_crop.jpg"),
            (Language::French, "Image enregistrée: photo_crop.jpg"),
            (Language::Italian, "Immagine salvata: photo_crop.jpg"),
        ] {
            set_language(language);
            assert_eq!(t("Imagem salva: photo_crop.jpg"), expected);
        }
        set_language(Language::English);
        assert_eq!(t("Imagem salva."), "Image saved.");
        set_language(Language::Portuguese);
    }

    /// The batch progress shown on the canvas: "Convertendo <n>/<total>".
    #[test]
    fn batch_progress_is_translated() {
        for (language, expected) in [
            (Language::Portuguese, "Convertendo 3/10"),
            (Language::English, "Converting 3/10"),
            (Language::Spanish, "Convirtiendo 3/10"),
            (Language::French, "Conversion 3/10"),
            (Language::Italian, "Conversione 3/10"),
        ] {
            set_language(language);
            assert_eq!(t("Convertendo 3/10"), expected);
        }
        set_language(Language::Portuguese);
    }

    /// `tests/fixtures/i18n_golden.json` records the output of `t()` in every language for every
    /// string literal of `src/` and for the run-time forms of the templates.
    #[test]
    fn golden_translations_unchanged() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/i18n_golden.json");
        let golden: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut differences = Vec::new();
        for (source, expected) in &golden {
            set_language(Language::Portuguese);
            assert_eq!(t(source), source.trim_end_matches("...").trim_end_matches('…'));
            for (code, language) in [
                ("en", Language::English),
                ("es", Language::Spanish),
                ("fr", Language::French),
                ("de", Language::German),
                ("it", Language::Italian),
                ("ja", Language::Japanese),
            ] {
                set_language(language);
                let actual = t(source);
                if actual != expected[code] {
                    differences.push(format!("{code} {source:?}: {actual:?} != {:?}", expected[code]));
                }
            }
        }
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }

    /// Text shown the same in every language: key names of the F1 list and words spelled alike
    /// in every language. Text without letters and the registry's default keys need no entry.
    const SAME_IN_EVERY_LANGUAGE: &[&str] = &[
        "← / →",
        "↑ / ↓",
        "Page Down / Page Up",
        "1–7",
        "Ctrl + 0–9",
        "B / H / J / S / I",
        "U / Shift+U",
        "Shift+J",
        "Pause (Windows)",
        "OK",
        "Zoom",
    ];

    /// The string literal at the start of `code`, unescaped, and the bytes it spans.
    fn string_literal(code: &str) -> Option<(String, usize)> {
        let mut chars = code.char_indices().peekable();
        if chars.next()?.1 != '"' {
            return None;
        }
        let mut text = String::new();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Some((text, i + 1)),
                '\\' => match chars.next()?.1 {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    '\n' => while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {},
                    'u' => {
                        let hex: String =
                            chars.by_ref().map(|(_, c)| c).skip(1).take_while(|c| *c != '}').collect();
                        text.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    escaped => text.push(escaped),
                },
                c => text.push(c),
            }
        }
        None
    }

    /// The string literals in `code` up to the parenthesis that closes the call `code` is the
    /// argument list of.
    fn call_literals(code: &str) -> Vec<String> {
        let (mut literals, mut depth, mut i) = (Vec::new(), 1, 0);
        while let Some(c) = code[i..].chars().next() {
            match c {
                '"' => {
                    let Some((text, len)) = string_literal(&code[i..]) else { break };
                    literals.push(text);
                    i += len;
                    continue;
                }
                '(' => depth += 1,
                ')' if depth == 1 => break,
                ')' => depth -= 1,
                _ => {}
            }
            i += c.len_utf8();
        }
        literals
    }

    /// The interface text written as a literal where it is shown: the first argument of `t()`
    /// (both branches of an `if` argument too), of the menu `item()`, of `tool_button()` and
    /// `dialog_header()`, of the notices `toast()` and the errors `fail()`, the text of the
    /// errors `Error::Message` and `Error::Detailed`, and the dialog titles.
    fn literal_ui_text(code: &str) -> Vec<String> {
        let mut found = Vec::new();
        for call in ["t(", "item(ui,", "tool_button(ui,", "dialog_header(ui,", "toast(", "fail(", "Message("]
        {
            for (at, _) in code.match_indices(call) {
                if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let argument = code[at + call.len()..].trim_start();
                if let Some((text, _)) = string_literal(argument) {
                    found.push(text);
                } else if argument.starts_with("if ") {
                    found.extend(call_literals(argument));
                }
            }
        }
        for (at, _) in code.match_indices("Detailed {") {
            let fields = code[at + "Detailed {".len()..].trim_start();
            if let Some(argument) = fields.strip_prefix("message:") {
                found.extend(string_literal(argument.trim_start()).map(|(text, _)| text));
            }
        }
        if let Some(start) = code.find("fn title(&self) -> &'static str {") {
            let body = &code[start..];
            let body = &body[..body.find("\n    }\n").unwrap()];
            found.extend(
                body.split("=> ").skip(1).filter_map(|arm| string_literal(arm).map(|(text, _)| text)),
            );
        }
        found
    }

    fn rust_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }

    /// Every interface text found in `src/` (this module aside, whose tests pass sample text to
    /// `t()`), the labels of the remappable shortcuts and the F1 rows are translated into all
    /// languages, or listed in [`SAME_IN_EVERY_LANGUAGE`].
    #[test]
    fn every_ui_string_has_all_languages() {
        for (source, entry) in table() {
            for text in [&entry.en, &entry.es, &entry.fr, &entry.de, &entry.it, &entry.ja] {
                assert!(!text.is_empty(), "{source:?} has an empty translation");
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        let mut texts = std::collections::BTreeSet::new();
        for file in files.iter().filter(|file| !file.starts_with(src.join("i18n"))) {
            texts.extend(literal_ui_text(&std::fs::read_to_string(file).unwrap()));
        }
        let literal_count = texts.len();
        assert!(literal_count > 200, "the scan found only {literal_count} texts");
        texts.extend(
            crate::shortcuts::SHORTCUTS.iter().filter_map(|shortcut| shortcut.label).map(str::to_owned),
        );
        for (keys, description) in crate::shortcuts::help_rows() {
            texts.insert(keys);
            texts.insert(description.to_owned());
        }
        let default_keys = |text: &str| {
            text.split(" / ")
                .all(|key| crate::shortcuts::SHORTCUTS.iter().any(|shortcut| shortcut.default == key))
        };
        let mut untranslated = Vec::new();
        for text in &texts {
            if SAME_IN_EVERY_LANGUAGE.contains(&text.as_str())
                || !text.chars().any(char::is_alphabetic)
                || default_keys(text)
            {
                continue;
            }
            let source = text.trim_end_matches("...").trim_end_matches('…');
            let versions: Vec<_> = [
                Language::English,
                Language::Spanish,
                Language::French,
                Language::German,
                Language::Italian,
                Language::Japanese,
            ]
            .into_iter()
            .map(|language| {
                set_language(language);
                t(text)
            })
            .collect();
            if versions.iter().any(String::is_empty) || versions.iter().all(|version| version == source) {
                untranslated.push(text.as_str());
            }
        }
        set_language(Language::Portuguese);
        assert!(untranslated.is_empty(), "untranslated interface text: {untranslated:#?}");
    }
}
