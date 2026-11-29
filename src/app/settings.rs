//! Persisted user settings and how they are loaded from and saved to storage.

use crate::{
    backend::{self, Format},
    i18n::{self, Language},
    keymap,
    model::Fit,
    save_dialog,
};

pub(crate) const TOOLBAR_BUTTON_SIZE: f32 = 30.0;
const REQUIRED_TOOLBAR_BUTTONS: usize = 4;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Theme {
    #[default]
    Dark,
    Light,
    #[serde(alias = "Blue")]
    Neon,
    System,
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

impl ToolbarButtons {
    pub(crate) fn width(&self) -> f32 {
        let optional_count = [
            self.open,
            self.save,
            self.previous,
            self.next,
            self.zoom_out,
            self.zoom_in,
            self.recycle,
            self.information,
        ]
        .into_iter()
        .filter(|&visible| visible)
        .count();
        (REQUIRED_TOOLBAR_BUTTONS + optional_count) as f32 * TOOLBAR_BUTTON_SIZE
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
        keymap::migrate_jpeg_shortcut(&mut settings.shortcuts);
        keymap::preserve_existing_x_shortcut(&mut settings.shortcuts);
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
            Format::Png => 100,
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
