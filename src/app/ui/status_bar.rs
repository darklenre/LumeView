//! The status bar at the bottom of the window.

use crate::{
    app::{ui::widgets::human_bytes, App},
    i18n::t,
    model::{self},
};
use eframe::egui::{self};

impl App {
    pub(crate) fn status_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar").exact_height(26.0).show_animated(
            ctx,
            self.settings.show_status_bar,
            |ui| {
                egui::ScrollArea::horizontal().id_salt("status_scroll").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if self.background.busy || self.document.loading.is_some() {
                            ui.spinner();
                            ui.label(t("Carregando"));
                        }
                        if let Some(im) = &self.document.image {
                            let (w, h) = im.dimensions();
                            ui.add_sized([180.0, 18.0], egui::Label::new(self.display_name()).truncate())
                                .on_hover_text(self.display_name());
                            ui.separator();
                            ui.label(format!("{w} × {h} px"));
                            ui.separator();
                            if !self.document.files.is_empty() {
                                ui.label(format!(
                                    "{}/{}",
                                    self.document.index + 1,
                                    self.document.files.len()
                                ));
                                ui.separator();
                            }
                            // Use this frame's remaining canvas size, including the optional bars.
                            let rect = self.view.canvas;
                            let (sx, sy) = model::display_scale(
                                self.view.fit,
                                self.view_dimensions(),
                                (rect.width(), rect.height()),
                                self.view.zoom,
                                self.view.pixel_ratio,
                            );
                            ui.label(if (sx - sy).abs() < 0.001 {
                                format!("{:.1}%", sx * self.view.pixel_ratio * 100.0)
                            } else {
                                format!(
                                    "{:.1}% × {:.1}%",
                                    sx * self.view.pixel_ratio * 100.0,
                                    sy * self.view.pixel_ratio * 100.0
                                )
                            });
                            ui.separator();
                            if let Some(bytes) = self.document.file_bytes {
                                ui.label(format!("{}: {}", t("Arquivo"), human_bytes(bytes)));
                            }
                            ui.label(format!("RAM: {}", human_bytes(w as u64 * h as u64 * 4)));
                            ui.separator();
                            ui.label(format!(
                                "{}: {}",
                                t("Criado em"),
                                self.document.created.as_deref().unwrap_or("—")
                            ))
                            .on_hover_text(t("Data de criação do arquivo no sistema"));
                            if self.document.has_alpha {
                                ui.label(t("Transparência"));
                            }
                            if self.edits.dirty {
                                ui.separator();
                                ui.label(t("Modificada"));
                            }
                        } else {
                            ui.label(t("Nenhuma imagem aberta"));
                        }
                    });
                });
            },
        );
    }
}
