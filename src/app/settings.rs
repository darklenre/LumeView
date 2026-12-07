//! Persisted user settings and how they are loaded from and saved to storage.

use crate::{
    backend::{self, Format},
    i18n::{self, Language},
    model::Fit,
    save_dialog, shortcuts,
};
use eframe::egui;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Theme {
    #[default]
    Dark,
    Light,
    #[serde(alias = "Blue")]
    Neon,
    System,
}

impl Theme {
    /// The egui theme the theme is drawn on; Neon is a dark theme with its own colors.
    pub(crate) fn preference(self) -> egui::ThemePreference {
        match self {
            Theme::Dark | Theme::Neon => egui::ThemePreference::Dark,
            Theme::Light => egui::ThemePreference::Light,
            Theme::System => egui::ThemePreference::System,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct ToolbarButtons {
    pub(crate) open: bool,
    pub(crate) save: bool,
    pub(crate) previous: bool,
    pub(crate) next: bool,
    pub(crate) zoom_out: bool,
    pub(crate) zoom_in: bool,
    pub(crate) recycle: bool,
    pub(crate) information: bool,
}

impl Default for ToolbarButtons {
    fn default() -> Self {
        Self {
            open: true,
            save: false,
            previous: false,
            next: false,
            zoom_out: true,
            zoom_in: true,
            recycle: true,
            information: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SettingsPage {
    Appearance,
    Toolbar,
    Viewing,
    Fullscreen,
    Export,
    Language,
    Shortcuts,
}

/// A named set of Save dialog options.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SaveProfile {
    pub(crate) name: String,
    pub(crate) format: crate::backend::Format,
    pub(crate) encoding: crate::backend::Encoding,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) fit: Fit,
    pub(crate) theme: Theme,
    pub(crate) language: Language,
    pub(crate) title_color: [u8; 3],
    pub(crate) screen_color: [u8; 3],
    pub(crate) checkerboard: bool,
    pub(crate) title_size: f32,
    pub(crate) title_position: u8,
    pub(crate) title_alignment: u8,
    pub(crate) show_art_title: bool,
    pub(crate) title_background_transparency: u8,
    pub(crate) jpeg_quality: u8,
    pub(crate) webp_quality: u8,
    pub(crate) jxl_quality: u8,
    pub(crate) save_quality: u8,
    pub(crate) save_format: Option<Format>,
    pub(crate) ratio: usize,
    pub(crate) slide_seconds: f32,
    pub(crate) show_toolbar: bool,
    pub(crate) toolbar_buttons: ToolbarButtons,
    pub(crate) show_status_bar: bool,
    pub(crate) show_title_bar: bool,
    pub(crate) auto_restart: bool,
    pub(crate) zoom_top_left: bool,
    pub(crate) menu_transparency: u8,
    pub(crate) manual_ratio: [f32; 2],
    pub(crate) neon_color: [u8; 3],
    pub(crate) shortcuts: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) selection_shape: crate::selection::Shape,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) selection_grid: crate::selection::Grid,
    /// Spacing in image pixels of the grid drawn over the image; 0 hides it.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) fixed_grid: u32,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) sort: crate::model::Sort,
    /// Recently opened files, newest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) recent: Vec<std::path::PathBuf>,
    /// Recently saved or exported files, newest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) recent_saved: Vec<std::path::PathBuf>,
    /// Keep the zoom factor when moving to another image.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) lock_zoom: bool,
    /// Keep the scroll position when moving to another image.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) keep_scroll: bool,
    /// The format options last chosen in the Save dialog.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) encoding: crate::backend::Encoding,
    /// Resize the window to each image that opens, within the screen.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) fit_window_to_images: bool,
    /// The watched folder includes its subfolders.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) watch_subfolders: bool,
    /// New images of the watched folder are only added to the list, not shown.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) watch_list_only: bool,
    /// Named sets of format options for the Save dialog.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) save_profiles: Vec<SaveProfile>,
    /// Named sets of batch conversion options.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) batch_profiles: Vec<crate::app::dialogs::BatchProfile>,
    /// Give saved files the modification date of the original.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) keep_date: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) slide_random: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) slide_stop_at_end: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) slide_fade: bool,
    /// The transition played when `slide_fade` is on.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) slide_transition: crate::slideshow::Transition,
    /// Music played during the slideshow and added to its video.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) slide_music: Option<std::path::PathBuf>,
    /// Text drawn on each slide, with `$` placeholders.
    #[serde(skip_serializing_if = "is_default")]
    pub(crate) slide_text: String,
}

/// How many recent files each list keeps.
const RECENT: usize = 15;

/// Puts `path` first in `list`, without duplicates, keeping at most [`RECENT`] entries.
pub(crate) fn remember(list: &mut Vec<std::path::PathBuf>, path: &std::path::Path) {
    list.retain(|p| p != path);
    list.insert(0, path.to_owned());
    list.truncate(RECENT);
}

/// Whether `value` is its type's default, so that settings added later are written only once
/// they change and older settings files keep their exact form.
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
impl Settings {
    /// Reads the settings saved in `storage`. Missing or unreadable settings
    /// fall back to the defaults with the system language; saved shortcut
    /// remaps are migrated to the current key names.
    pub(crate) fn load(storage: Option<&dyn eframe::Storage>) -> Settings {
        let mut settings: Settings = storage
            .and_then(|s| s.get_string("settings"))
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| Settings { language: i18n::system_language(), ..Settings::default() });
        shortcuts::migrate_jpeg_shortcut(&mut settings.shortcuts);
        shortcuts::preserve_existing_x_shortcut(&mut settings.shortcuts);
        if let Some(binding) = settings.shortcuts.remove("Ctrl+Shift+S") {
            if binding != "Ctrl+Shift+S" {
                settings.shortcuts.entry("W".into()).or_insert(binding);
            }
        }
        settings
    }

    /// Writes the settings to `storage` under the `"settings"` key.
    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        if let Ok(s) = serde_json::to_string(self) {
            storage.set_string("settings", s);
        }
    }

    pub(crate) fn export_quality(&self, format: Format) -> u8 {
        match format {
            Format::Jpeg => self.jpeg_quality,
            Format::Webp => self.webp_quality,
            Format::Jxl => self.jxl_quality,
            Format::Avif | Format::Jp2 | Format::Pdf => self.save_quality,
            Format::Png
            | Format::Gif
            | Format::Bmp
            | Format::Tiff
            | Format::Ico
            | Format::Tga
            | Format::Pnm => 100,
        }
    }

    pub(crate) fn remember_save(&mut self, format: Format, quality: Option<u8>) {
        self.save_format = Some(format);
        if let Some(quality) = quality {
            self.save_quality = quality;
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fit: Fit::Large,
            theme: Theme::Dark,
            language: Language::English,
            title_color: [0, 255, 0],
            screen_color: [0, 0, 0],
            checkerboard: true,
            title_size: 14.0,
            title_position: 0,
            title_alignment: 0,
            show_art_title: true,
            title_background_transparency: 75,
            jpeg_quality: 80,
            webp_quality: 80,
            jxl_quality: backend::DEFAULT_JXL_QUALITY,
            save_quality: save_dialog::DEFAULT_QUALITY,
            save_format: None,
            ratio: 3,
            slide_seconds: 4.0,
            show_toolbar: true,
            toolbar_buttons: ToolbarButtons::default(),
            show_status_bar: false,
            show_title_bar: true,
            auto_restart: true,
            zoom_top_left: false,
            menu_transparency: 0,
            manual_ratio: [2.0, 1.0],
            neon_color: [0, 255, 200],
            shortcuts: Default::default(),
            selection_shape: crate::selection::Shape::default(),
            selection_grid: crate::selection::Grid::default(),
            fixed_grid: 0,
            sort: crate::model::Sort::default(),
            recent: Vec::new(),
            recent_saved: Vec::new(),
            lock_zoom: false,
            keep_scroll: false,
            encoding: crate::backend::Encoding::default(),
            fit_window_to_images: false,
            watch_subfolders: false,
            watch_list_only: false,
            save_profiles: Vec::new(),
            batch_profiles: Vec::new(),
            keep_date: false,
            slide_random: false,
            slide_stop_at_end: false,
            slide_fade: false,
            slide_text: String::new(),
            slide_transition: crate::slideshow::Transition::Fade,
            slide_music: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ui::TOOLBAR_BUTTON_SIZE;
    use std::collections::BTreeMap;

    #[test]
    fn save_format_and_quality_persist_independently_of_export() {
        let mut settings: Settings = serde_json::from_str(r#"{"jpeg_quality":75}"#).unwrap();
        assert_eq!(settings.save_quality, save_dialog::DEFAULT_QUALITY);
        assert_eq!(settings.save_format, None);
        settings.remember_save(Format::Jxl, Some(60));
        let saved = serde_json::to_string(&settings).unwrap();
        let mut restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.save_format, Some(Format::Jxl));
        restored.remember_save(Format::Png, None);
        let saved = serde_json::to_string(&restored).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.save_format, Some(Format::Png));
        assert_eq!(restored.save_quality, 60);
        assert_eq!(restored.export_quality(Format::Jpeg), 75);
    }
    #[test]
    fn toolbar_button_defaults_apply_to_existing_settings() {
        let settings: Settings = serde_json::from_str(r#"{"show_toolbar":true}"#).unwrap();
        let buttons = settings.toolbar_buttons;
        assert!(settings.show_toolbar);
        assert!(buttons.open && buttons.recycle && buttons.information);
        assert!(!buttons.save && !buttons.previous && !buttons.next);
        assert!(buttons.zoom_out && buttons.zoom_in);
        assert_eq!(buttons.width(), 9.0 * TOOLBAR_BUTTON_SIZE);

        let saved: Settings =
            serde_json::from_str(r#"{"toolbar_buttons":{"open":false,"next":true}}"#).unwrap();
        assert!(!saved.toolbar_buttons.open);
        assert!(saved.toolbar_buttons.next && saved.toolbar_buttons.recycle);
        assert!(!saved.toolbar_buttons.previous);
        assert!(saved.toolbar_buttons.zoom_out && saved.toolbar_buttons.zoom_in);
    }

    #[test]
    fn toolbar_buttons_can_be_saved_independently() {
        let settings = Settings {
            toolbar_buttons: ToolbarButtons {
                open: false,
                save: true,
                previous: true,
                next: false,
                zoom_out: false,
                zoom_in: true,
                recycle: false,
                information: false,
            },
            ..Settings::default()
        };
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        let buttons = restored.toolbar_buttons;
        assert!(buttons.save && buttons.previous);
        assert!(!buttons.open && !buttons.next && !buttons.recycle && !buttons.information);
        assert!(!buttons.zoom_out && buttons.zoom_in);
        assert_eq!(buttons.width(), 7.0 * TOOLBAR_BUTTON_SIZE);
    }

    #[test]
    fn old_settings_keep_opaque_menus_and_transparency_persists() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.menu_transparency, 0);
        settings.menu_transparency = 100;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.menu_transparency, 100);
    }
    #[test]
    fn fullscreen_title_visibility_persists_when_disabled() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.show_art_title);
        assert_eq!(settings.title_background_transparency, 75);
        settings.title_background_transparency = 40;
        settings.show_art_title = false;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert!(!restored.show_art_title);
        assert_eq!(restored.title_background_transparency, 40);
    }
    #[test]
    fn zoom_alignment_defaults_to_center_and_persists() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.zoom_top_left);
        settings.zoom_top_left = true;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert!(restored.zoom_top_left);
    }

    /// In-memory eframe storage holding at most the `"settings"` key.
    #[derive(Default)]
    struct Memory(Option<String>);

    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.clone().filter(|_| key == "settings")
        }
        fn set_string(&mut self, key: &str, value: String) {
            assert_eq!(key, "settings");
            self.0 = Some(value);
        }
        fn flush(&mut self) {}
    }

    fn load_shortcuts(shortcuts: &str) -> BTreeMap<String, String> {
        let storage = Memory(Some(format!(r#"{{"shortcuts":{shortcuts}}}"#)));
        Settings::load(Some(&storage)).shortcuts
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn missing_or_unreadable_settings_load_the_defaults_in_the_system_language() {
        let defaults =
            serde_json::to_value(Settings { language: i18n::system_language(), ..Settings::default() })
                .unwrap();
        for storage in [None, Some(Memory::default()), Some(Memory(Some("{not json".into())))] {
            let settings = Settings::load(storage.as_ref().map(|s| s as &dyn eframe::Storage));
            assert!(settings.language == i18n::system_language());
            assert_eq!(serde_json::to_value(&settings).unwrap(), defaults);
        }
    }

    #[test]
    fn settings_saved_to_storage_load_back() {
        let mut storage = Memory::default();
        let settings = Settings { jpeg_quality: 55, theme: Theme::Light, ..Settings::default() };
        settings.save(&mut storage);
        let loaded = Settings::load(Some(&storage));
        assert_eq!(serde_json::to_value(&loaded).unwrap(), serde_json::to_value(&settings).unwrap());
    }

    #[test]
    fn load_moves_a_custom_s_binding_to_the_jpeg_export() {
        assert_eq!(load_shortcuts(r#"{"S":"Alt+K"}"#), map(&[("E", "Alt+K")]));
        assert_eq!(load_shortcuts(r#"{"S":"S"}"#), BTreeMap::new());
        assert_eq!(load_shortcuts(r#"{"S":"Alt+K","E":"Alt+E"}"#), map(&[("E", "Alt+E")]));
    }

    #[test]
    fn load_moves_a_custom_ctrl_shift_s_binding_to_the_webp_export() {
        assert_eq!(load_shortcuts(r#"{"Ctrl+Shift+S":"Alt+K"}"#), map(&[("W", "Alt+K")]));
        assert_eq!(load_shortcuts(r#"{"Ctrl+Shift+S":"Ctrl+Shift+S"}"#), BTreeMap::new());
        assert_eq!(load_shortcuts(r#"{"Ctrl+Shift+S":"Alt+K","W":"Alt+W"}"#), map(&[("W", "Alt+W")]));
    }

    #[test]
    fn load_moves_the_jpeg_xl_export_off_a_custom_x_binding() {
        assert_eq!(load_shortcuts(r#"{"E":"X"}"#), map(&[("E", "X"), ("X", "D")]));
        assert_eq!(load_shortcuts(r#"{"X":"Alt+J"}"#), map(&[("X", "Alt+J")]));
    }

    #[test]
    fn recent_lists_put_the_latest_first_without_duplicates() {
        let mut list = Vec::new();
        for n in 0..20 {
            remember(&mut list, std::path::Path::new(&format!("{n}.png")));
        }
        remember(&mut list, std::path::Path::new("10.png"));
        assert_eq!(list.len(), 15);
        assert_eq!(list[0], std::path::Path::new("10.png"));
        assert_eq!(list[1], std::path::Path::new("19.png"));
        assert_eq!(list.iter().filter(|p| p.ends_with("10.png")).count(), 1);
    }

    #[test]
    fn selection_settings_persist_once_changed() {
        let settings = Settings {
            selection_shape: crate::selection::Shape::Ellipse,
            selection_grid: crate::selection::Grid::GoldenSection,
            fixed_grid: 50,
            ..Settings::default()
        };
        let loaded: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(loaded.selection_shape, crate::selection::Shape::Ellipse);
        assert_eq!(loaded.selection_grid, crate::selection::Grid::GoldenSection);
        assert_eq!(loaded.fixed_grid, 50);
        assert!(!serde_json::to_string(&Settings::default()).unwrap().contains("selection_shape"));
    }

    #[test]
    fn current_release_settings_round_trip() {
        let fixture = include_str!("../../tests/fixtures/settings_v0_38_11.json");
        let settings: Settings = serde_json::from_str(fixture).unwrap();
        assert!(settings.fit == Fit::Custom);
        assert!(settings.theme == Theme::Neon);
        assert!(settings.language == Language::Spanish);
        assert_eq!(settings.save_format, Some(Format::Webp));
        assert_eq!(settings.save_quality, 64);
        assert_eq!(settings.title_size, 17.5);
        assert_eq!(settings.manual_ratio, [4.5, 3.25]);
        assert!(settings.toolbar_buttons.save && !settings.toolbar_buttons.open);
        assert_eq!(settings.shortcuts.get("Ctrl+S").map(String::as_str), Some("Ctrl+Alt+S"));
        assert_eq!(serde_json::to_string(&settings).unwrap(), fixture);
    }
}
