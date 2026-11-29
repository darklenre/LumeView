//! The compact toolbar below the menu bar.

use crate::{
    app::{settings::ToolbarButtons, ui::widgets::tool_button, App},
    model::Fit,
};
use eframe::egui::{self, Pos2, Vec2};
use std::time::Instant;

/// Side length of a toolbar button.
pub(crate) const TOOLBAR_BUTTON_SIZE: f32 = 30.0;
/// Buttons that are always shown: 1:1, fit, fullscreen and slideshow.
const REQUIRED_TOOLBAR_BUTTONS: usize = 4;

impl ToolbarButtons {
    /// Width of the toolbar with the visible optional buttons.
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

impl App {
    pub(crate) fn toolbar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_toolbar {
            return;
        }
        let toolbar = egui::Area::new(egui::Id::new("compact_toolbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(0.0, self.chrome.menu_bottom))
            .show(ctx, |ui| {
                self.menu_visuals(ui);
                if self.chrome.fullscreen {
                    ui.set_opacity(self.chrome.opacity);
                }
                ui.set_width(self.settings.toolbar_buttons.width());
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.spacing_mut().interact_size.y = TOOLBAR_BUTTON_SIZE;
                egui::Frame::new().fill(ui.visuals().panel_fill).show(ui, |ui| {
                    ui.add_enabled_ui(
                        !self.background.busy
                            && !self.edits.editor.pending()
                            && self.document.loading.is_none()
                            && self.feedback.dialog.is_none()
                            && self.feedback.error.is_none(),
                        |ui| {
                            ui.horizontal(|ui| {
                                let loaded = self.document.image.is_some();
                                if self.settings.toolbar_buttons.open && tool_button(ui, "Abrir", true) {
                                    self.choose_open();
                                }
                                if self.settings.toolbar_buttons.save && tool_button(ui, "Salvar", loaded) {
                                    self.save_original();
                                }
                                if self.settings.toolbar_buttons.previous
                                    && tool_button(ui, "Anterior", !self.document.files.is_empty())
                                {
                                    self.navigate(-1);
                                }
                                if self.settings.toolbar_buttons.next
                                    && tool_button(ui, "Próxima", !self.document.files.is_empty())
                                {
                                    self.navigate(1);
                                }
                                if self.settings.toolbar_buttons.zoom_out && tool_button(ui, "−", loaded) {
                                    self.zoom_by(0.8);
                                }
                                if self.settings.toolbar_buttons.zoom_in && tool_button(ui, "+", loaded) {
                                    self.zoom_by(1.25);
                                }
                                if self.settings.toolbar_buttons.recycle
                                    && tool_button(ui, "Enviar à lixeira", self.document.path.is_some())
                                {
                                    self.confirm_delete(false);
                                }
                                if tool_button(ui, "1:1", loaded) {
                                    self.set_fit(Fit::Original);
                                }
                                if tool_button(ui, "Ajustar", loaded) {
                                    self.set_fit(Fit::All);
                                }

                                if tool_button(ui, "Tela cheia / janela", true) {
                                    self.toggle_fullscreen(ctx);
                                }
                                if tool_button(
                                    ui,
                                    if self.slideshow.active {
                                        "Parar apresentação"
                                    } else {
                                        "Iniciar apresentação"
                                    },
                                    !self.document.files.is_empty(),
                                ) {
                                    self.slideshow.active = !self.slideshow.active;
                                    self.slideshow.last_advance = Instant::now();
                                }
                                if self.settings.toolbar_buttons.information
                                    && tool_button(ui, "Informações da imagem", loaded)
                                {
                                    self.show_information();
                                }
                            });
                        },
                    );
                });
            });
        self.chrome.rect = self.chrome.rect.union(toolbar.response.rect);
    }
}
