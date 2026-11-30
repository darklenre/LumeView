//! The Preferences dialog and its pages.

use super::Outcome;
use crate::{
    app::{
        actions::FITS,
        settings::{SettingsPage, Theme},
        App,
    },
    i18n::{t, Language},
    preferences, shortcuts,
};
use eframe::egui::{self, Color32, Vec2};

/// Shows the page list on the left and the selected page on the right.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui) -> Outcome {
    ui.set_min_width(760.0);
    ui.set_max_width(760.0);
    ui.horizontal_top(|ui| {
        ui.set_max_height(400.0);
        ui.allocate_ui_with_layout(Vec2::new(170.0, 400.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            for (page, label) in [
                (SettingsPage::Appearance, "Appearance"),
                (SettingsPage::Toolbar, "Toolbar"),
                (SettingsPage::Viewing, "Viewing"),
                (SettingsPage::Fullscreen, "Fullscreen / Slideshow"),
                (SettingsPage::Export, "Export options"),
                (SettingsPage::Language, "Language"),
                (SettingsPage::Shortcuts, "Shortcuts"),
            ] {
                ui.selectable_value(&mut app.feedback.settings_page, page, t(label));
            }
        });
        ui.add_sized([1.0, 400.0], egui::Separator::default().vertical());
        ui.allocate_ui_with_layout(Vec2::new(560.0, 400.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| match app.feedback.settings_page {
                SettingsPage::Appearance => appearance(app, ui),
                SettingsPage::Toolbar => toolbar(app, ui),
                SettingsPage::Viewing => viewing(app, ui),
                SettingsPage::Fullscreen => fullscreen(app, ui),
                SettingsPage::Export => export(app, ui),
                SettingsPage::Shortcuts => shortcuts(app, ui),
                SettingsPage::Language => language(app, ui),
            });
        });
    });
    ui.separator();
    ui.small(t("Preferences are saved when the app closes."));
    Outcome::Keep
}

/// Theme, transparency and checkerboard options.
fn appearance(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Appearance"));
    ui.separator();
    ui.checkbox(&mut app.settings.checkerboard, t("Checkerboard background for transparency"));
    ui.label(t("Menu transparency"));
    ui.add(egui::Slider::new(&mut app.settings.menu_transparency, 0..=100).suffix("%"));
    ui.label(t("Theme"));
    for (theme, name) in [
        (Theme::Dark, "Dark"),
        (Theme::Light, "Light"),
        (Theme::Neon, "Neon + black"),
        (Theme::System, "System"),
    ] {
        if ui.radio_value(&mut app.settings.theme, theme, t(name)).clicked() && theme == Theme::Neon {
            app.settings.screen_color = [0, 0, 0];
        }
    }
    if app.settings.theme == Theme::Neon {
        ui.horizontal(|ui| {
            ui.label(t("Neon color"));
            preferences::color_button(ui, &t("Choose"), &mut app.settings.neon_color);
        });
    }
}

/// Which toolbar buttons are shown.
fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Toolbar"));
    ui.separator();
    let buttons = &mut app.settings.toolbar_buttons;
    ui.checkbox(&mut buttons.open, t("Open"));
    ui.checkbox(&mut buttons.save, t("Save"));
    ui.checkbox(&mut buttons.previous, t("Previous"));
    ui.checkbox(&mut buttons.next, t("Next"));
    ui.checkbox(&mut buttons.zoom_out, t("Zoom out"));
    ui.checkbox(&mut buttons.zoom_in, t("Zoom in"));
    ui.checkbox(&mut buttons.recycle, t("Move to recycle bin"));
    ui.checkbox(&mut buttons.information, t("Image information"));
}

/// Folder end, zoom alignment and initial fit.
fn viewing(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Viewing"));
    ui.separator();
    ui.checkbox(&mut app.settings.auto_restart, t("Automatically restart at the end of the folder"));
    let mut top_left = app.settings.zoom_top_left;
    if ui.checkbox(&mut top_left, t("Start zoom at the top-left corner (C)")).changed() {
        app.toggle_zoom_alignment();
    }
    ui.separator();
    ui.label(t("Startup mode"));
    for (label, fit) in FITS {
        ui.radio_value(&mut app.settings.fit, fit, t(label));
    }
}

/// Full-screen zoom, colors, title text and slideshow interval.
fn fullscreen(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Fullscreen / Slideshow"));
    ui.separator();
    ui.label(t("Zoom mode (1–7)"));
    for (label, fit) in FITS {
        if ui.radio(app.view.wheel_fit == fit, t(label)).clicked() {
            app.set_fit(fit);
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(t("Screen color"));
        preferences::color_button(ui, &t("Choose"), &mut app.settings.screen_color);
    });
    ui.horizontal(|ui| {
        ui.label(t("Fullscreen title color"));
        preferences::color_button(ui, &t("Choose"), &mut app.settings.title_color);
    });
    ui.horizontal(|ui| {
        ui.label(t("Text background transparency"));
        ui.add(
            egui::DragValue::new(&mut app.settings.title_background_transparency).range(0..=100).suffix("%"),
        );
    });
    ui.horizontal(|ui| {
        ui.label(t("Text size"));
        ui.add(egui::DragValue::new(&mut app.settings.title_size).range(10.0..=36.0).suffix(" px"));
    });
    ui.horizontal(|ui| {
        ui.label(t("Text position"));
        for (i, name) in ["Top", "Middle", "Bottom"].iter().enumerate() {
            ui.radio_value(&mut app.settings.title_position, i as u8, t(name));
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Text alignment"));
        for (i, name) in ["Left", "Center", "Right"].iter().enumerate() {
            ui.radio_value(&mut app.settings.title_alignment, i as u8, t(name));
        }
    });
    ui.checkbox(&mut app.settings.show_art_title, t("Show artwork title (T, fullscreen only)"));
    ui.checkbox(&mut app.chrome.hide_cursor, t("Hide mouse cursor in fullscreen (F11)"));
    ui.horizontal(|ui| {
        ui.label(t("Slideshow interval"));
        ui.add(egui::DragValue::new(&mut app.settings.slide_seconds).range(1.0..=30.0).speed(0.5));
        ui.label(t("seconds"));
    });
}

/// Export quality per format.
fn export(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Export quality"));
    ui.separator();
    ui.label("JPEG");
    ui.add(egui::Slider::new(&mut app.settings.jpeg_quality, 1..=100).suffix("%"));
    ui.label("WebP");
    ui.add(egui::Slider::new(&mut app.settings.webp_quality, 1..=100).suffix("%"));
    ui.label("JPEG XL");
    ui.add(egui::Slider::new(&mut app.settings.jxl_quality, 1..=100).suffix("%"));
}

/// Remappable shortcuts.
fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Custom shortcuts"));
    ui.separator();
    ui.label(t("Type a key or combination, such as Alt+K or Ctrl+Shift+R."));
    ui.small(t("Navigation, clipboard, Esc and Enter keep standard shortcuts."));
    for (shortcut, label) in
        shortcuts::SHORTCUTS.iter().filter_map(|shortcut| Some((shortcut, shortcut.label?)))
    {
        ui.horizontal(|ui| {
            ui.add_sized([255.0, 24.0], egui::Label::new(t(label)));
            let value = app
                .settings
                .shortcuts
                .entry(shortcut.default.into())
                .or_insert_with(|| shortcut.default.into());
            ui.add(egui::TextEdit::singleline(value).desired_width(150.0));
        });
    }
    if !shortcuts::validate(&app.settings.shortcuts) {
        ui.colored_label(
            Color32::RED,
            t("Invalid, reserved or duplicate shortcut. Defaults apply until corrected."),
        );
    }
    if ui.button(t("Restore default shortcuts")).clicked() {
        app.settings.shortcuts.clear();
    }
}

/// Interface language.
fn language(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Language"));
    ui.separator();
    ui.radio_value(&mut app.settings.language, Language::German, "Deutsch");
    ui.radio_value(&mut app.settings.language, Language::English, "English");
    ui.radio_value(&mut app.settings.language, Language::Spanish, "Español");
    ui.radio_value(&mut app.settings.language, Language::French, "Français");
    ui.radio_value(&mut app.settings.language, Language::Italian, "Italiano");
    ui.radio_value(&mut app.settings.language, Language::Portuguese, "Português");
    ui.radio_value(&mut app.settings.language, Language::Japanese, "日本語");
}
