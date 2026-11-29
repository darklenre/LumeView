//! The keyboard shortcuts dialog (F1).

use super::Outcome;
use crate::{dialog_art, i18n::t, icons, platform, shortcuts};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

/// Lists the shortcuts with the kitten artwork overlaid beside the Page Down row.
pub(super) fn show(ui: &mut egui::Ui, shortcuts_art: Option<&egui::TextureHandle>) -> Outcome {
    ui.set_width(650.0);
    egui::ScrollArea::vertical().max_height(500.0).show(ui, |ui| {
        ui.label(format!("LumeView {}", env!("CARGO_PKG_VERSION")));
        ui.separator();
        let mut art_bounds = None;
        for (k, v) in shortcuts::help_rows()
            .into_iter()
            .filter(|(k, _)| platform::PAUSE_KEY_AVAILABLE || k != "Pause (Windows)")
        {
            ui.horizontal_wrapped(|ui| {
                icons::shortcut(ui, &shortcuts::current_label(&t(&k)));
                ui.label(t(v));
            });
            if k == "Page Down / Page Up" {
                art_bounds = Some(Rect::from_min_size(
                    Pos2::new(ui.max_rect().right() - dialog_art::DISPLAY_SIZE, ui.cursor().top()),
                    Vec2::splat(dialog_art::DISPLAY_SIZE),
                ));
            }
        }
        ui.separator();
        ui.label(t("Edições comuns ficam em memória até exportar. Navegar descarta essas edições. \
            Recorte JPEG sem perdas salva uma cópia com sufixo _crop, _crop1, _crop2, \
            preservando o original. JPEG com orientação EXIF diferente de 1 usa recorte comum \
            nesta versão."));
        ui.label(t("Imagens animadas e multipáginas: apenas o primeiro quadro. Sem OCR, miniaturas, \
            impressão, captura de tela, filtros 8BF ou edição IPTC nesta versão."));
        if let (Some(texture), Some(bounds)) = (&shortcuts_art, art_bounds) {
            // Overlay within the scrolling content; do not push shortcut rows down.
            ui.painter().image(
                texture.id(),
                bounds,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    });
    Outcome::Keep
}
