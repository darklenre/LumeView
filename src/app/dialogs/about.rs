//! The About dialog.

use super::{Dialog, Outcome};
use crate::{app::App, i18n::t};
use eframe::egui::{self, Vec2};

/// Shows the logo, version and credits, with a button that opens the dependency list.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.horizontal(|ui| {
        ui.image((app.logo.id(), Vec2::splat(96.0)));
        ui.vertical(|ui| {
            ui.heading("LumeView");
            ui.horizontal(|ui| {
                ui.label(format!("{} · {} bits", env!("CARGO_PKG_VERSION"), usize::BITS));
                ui.hyperlink_to("GitHub", "https://github.com/flavw/LumeView");
            });
            ui.label(t("Um visualizador de imagens simples e rápido."));
            ui.label(t("Este gatinho se chama Lume."));
            ui.label(t("Criado por flavw · CC0 1.0"));
        });
    });
    ui.add_space(8.0);
    if ui.button(t("Dependências")).clicked() {
        app.feedback.dialog = Some(Dialog::Dependencies);
        outcome = Outcome::Close;
    }
    outcome
}
