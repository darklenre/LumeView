//! The interface language and the translation of interface text. Text is written in Portuguese;
//! `translations.json` maps each Portuguese text to its English, Spanish, French and Italian
//! versions.

use std::{cell::Cell, collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Language {
    #[default]
    Portuguese,
    English,
    Spanish,
    French,
    Italian,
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
        "it" => Language::Italian,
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
        assert!(language_for_locale("ja-JP") == Language::English);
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
    it: String,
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
        Language::Italian => &entry.it,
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
        // "Exportar WebP (Qld 80%)", "Exportar PNG (sem perdas)"
        return format!(
            "{} {}",
            part("Exportar"),
            rest.replace("Qld", part("Qld")).replace("sem perdas", part("sem perdas"))
        );
    }
    if let Some(rest) = text.strip_prefix("Recorte salvo: ") {
        return format!("{}: {rest}", part("Recorte salvo"));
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
        assert_eq!(t("Recorte salvo: photo_crop.jpg"), "Recorte guardado: photo_crop.jpg");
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
        assert_eq!(t("Recorte salvo: photo_crop.jpg"), "Selezione salvata: photo_crop.jpg");
        assert_eq!(t("Não há uma imagem na área de transferência."), "Non ci sono immagini negli appunti.");
        assert_eq!(t("Pausar / continuar apresentação"), "Pausa / riprendi presentazione");
        assert_eq!(t("Shift + setas"), "Maiusc + frecce");
        assert_eq!(t("M ou V / C / G / T"), "M o V / C / G / T");
        assert_eq!(t("Imagem aberta"), "Immagine aperta");
        assert_eq!(t("Abrir imagem"), "Apri immagine");
        let saved = serde_json::to_string(&Language::Italian).unwrap();
        assert!(serde_json::from_str::<Language>(&saved).unwrap() == Language::Italian);
        set_language(Language::Portuguese);
        assert_eq!(t("Arquivo"), "Arquivo");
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
                ("it", Language::Italian),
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
}
