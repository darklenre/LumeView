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
                (SettingsPage::Appearance, "Aparência"),
                (SettingsPage::Toolbar, "Barra de ferramentas"),
                (SettingsPage::Viewing, "Visualização"),
                (SettingsPage::Fullscreen, "Tela cheia / Apresentação"),
                (SettingsPage::Export, "Exportação"),
                (SettingsPage::Language, "Idioma"),
                (SettingsPage::Shortcuts, "Atalhos"),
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
    ui.small(t("Preferências são salvas ao fechar o aplicativo."));
    Outcome::Keep
}

/// Theme, transparency and checkerboard options.
fn appearance(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Aparência"));
    ui.separator();
    ui.checkbox(&mut app.settings.checkerboard, t("Fundo quadriculado para transparência"));
    ui.label(t("Transparência dos menus"));
    ui.add(egui::Slider::new(&mut app.settings.menu_transparency, 0..=100).suffix("%"));
    ui.label(t("Tema"));
    for (theme, name) in [
        (Theme::Dark, "Escuro"),
        (Theme::Light, "Claro"),
        (Theme::Neon, "Neon + preto"),
        (Theme::System, "Sistema"),
    ] {
        if ui.radio_value(&mut app.settings.theme, theme, t(name)).clicked() && theme == Theme::Neon {
            app.settings.screen_color = [0, 0, 0];
        }
    }
    if app.settings.theme == Theme::Neon {
        ui.horizontal(|ui| {
            ui.label(t("Cor neon"));
            preferences::color_button(ui, &t("Escolher"), &mut app.settings.neon_color);
        });
    }
}

/// Which toolbar buttons are shown.
fn toolbar(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Barra de ferramentas"));
    ui.separator();
    let buttons = &mut app.settings.toolbar_buttons;
    ui.checkbox(&mut buttons.open, t("Abrir"));
    ui.checkbox(&mut buttons.save, t("Salvar"));
    ui.checkbox(&mut buttons.previous, t("Anterior"));
    ui.checkbox(&mut buttons.next, t("Próxima"));
    ui.checkbox(&mut buttons.zoom_out, t("Reduzir"));
    ui.checkbox(&mut buttons.zoom_in, t("Ampliar"));
    ui.checkbox(&mut buttons.recycle, t("Enviar à lixeira"));
    ui.checkbox(&mut buttons.information, t("Informações da imagem"));
}

/// Folder end, zoom alignment and initial fit.
fn viewing(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Visualização"));
    ui.separator();
    ui.checkbox(&mut app.settings.auto_restart, t("Reiniciar automaticamente ao chegar ao fim da pasta"));
    let mut top_left = app.settings.zoom_top_left;
    if ui.checkbox(&mut top_left, t("Iniciar zoom no canto superior esquerdo (C)")).changed() {
        app.toggle_zoom_alignment();
    }
    ui.separator();
    ui.label(t("Modo inicial"));
    for (label, fit) in FITS {
        ui.radio_value(&mut app.settings.fit, fit, t(label));
    }
}

/// Full-screen zoom, colors, title text and slideshow interval.
fn fullscreen(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Tela cheia / Apresentação"));
    ui.separator();
    ui.label(t("Modo de zoom (1–7)"));
    for (label, fit) in FITS {
        if ui.radio(app.view.wheel_fit == fit, t(label)).clicked() {
            app.set_fit(fit);
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(t("Cor da tela"));
        preferences::color_button(ui, &t("Escolher"), &mut app.settings.screen_color);
    });
    ui.horizontal(|ui| {
        ui.label(t("Cor do título em tela cheia"));
        preferences::color_button(ui, &t("Escolher"), &mut app.settings.title_color);
    });
    ui.horizontal(|ui| {
        ui.label(t("Transparência do fundo do texto"));
        ui.add(
            egui::DragValue::new(&mut app.settings.title_background_transparency).range(0..=100).suffix("%"),
        );
    });
    ui.horizontal(|ui| {
        ui.label(t("Tamanho do texto"));
        ui.add(egui::DragValue::new(&mut app.settings.title_size).range(10.0..=36.0).suffix(" px"));
    });
    ui.horizontal(|ui| {
        ui.label(t("Posição do texto"));
        for (i, name) in ["Topo", "Meio", "Embaixo"].iter().enumerate() {
            ui.radio_value(&mut app.settings.title_position, i as u8, t(name));
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Alinhamento do texto"));
        for (i, name) in ["Esquerda", "Centro", "Direita"].iter().enumerate() {
            ui.radio_value(&mut app.settings.title_alignment, i as u8, t(name));
        }
    });
    ui.checkbox(&mut app.settings.show_art_title, t("Mostrar título da arte (T, somente em tela cheia)"));
    ui.checkbox(&mut app.chrome.hide_cursor, t("Ocultar cursor em tela cheia (F11)"));
    ui.horizontal(|ui| {
        ui.label(t("Intervalo da apresentação"));
        ui.add(egui::DragValue::new(&mut app.settings.slide_seconds).range(1.0..=30.0).speed(0.5));
        ui.label(t("segundos"));
    });
}

/// Export quality per format.
fn export(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Qualidade de exportação"));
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
    ui.heading(t("Atalhos personalizáveis"));
    ui.separator();
    ui.label(t("Digite a tecla ou combinação, por exemplo Alt+K ou Ctrl+Shift+R."));
    ui.small(t("Navegação, área de transferência, Esc e Enter mantêm os atalhos padrão."));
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
            t("Atalho inválido, reservado ou repetido. Os padrões serão usados até corrigir."),
        );
    }
    if ui.button(t("Restaurar atalhos padrão")).clicked() {
        app.settings.shortcuts.clear();
    }
}

/// Interface language.
fn language(app: &mut App, ui: &mut egui::Ui) {
    ui.heading(t("Idioma"));
    ui.separator();
    ui.radio_value(&mut app.settings.language, Language::German, "Deutsch");
    ui.radio_value(&mut app.settings.language, Language::English, "English");
    ui.radio_value(&mut app.settings.language, Language::Spanish, "Español");
    ui.radio_value(&mut app.settings.language, Language::French, "Français");
    ui.radio_value(&mut app.settings.language, Language::Italian, "Italiano");
    ui.radio_value(&mut app.settings.language, Language::Portuguese, "Português");
    ui.radio_value(&mut app.settings.language, Language::Japanese, "日本語");
}
