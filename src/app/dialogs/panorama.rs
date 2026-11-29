//! The panorama dialog.

use super::Outcome;
use crate::{
    app::{messages::Message, App},
    i18n::t,
    icons, panorama, platform, preferences,
};
use eframe::egui;

/// State of the panorama dialog.
pub(crate) struct Panorama {
    /// The images to join, in order.
    pub(crate) files: Vec<panorama::Input>,
    pub(crate) vertical: bool,
    /// Typed gap between images in pixels.
    pub(crate) gap: String,
    pub(crate) color: [u8; 3],
}

/// Collects and orders the images and starts building the panorama in the background.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Panorama) -> Outcome {
    let Panorama { files, vertical, gap, color } = state;
    let mut outcome = Outcome::Keep;
    ui.set_width(520.0);
    if ui.button(t("Adicionar imagens")).clicked() {
        if let Some(selected) = platform::file_dialog()
            .add_filter(
                t("Imagens"),
                &[
                    "jpg", "jpeg", "png", "webp", "avif", "gif", "bmp", "tif", "tiff", "heic", "ico", "svg",
                    "svgz",
                ],
            )
            .pick_files()
        {
            files.extend(selected.into_iter().map(panorama::Input::File));
        }
    }
    if ui.add_enabled(app.document.image.is_some(), egui::Button::new(t("Adicionar imagem aberta"))).clicked()
    {
        if let Some(pixels) = &app.document.image {
            files.push(panorama::Input::Opened {
                pixels: pixels.clone(),
                name: app
                    .document
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| t("Documento em memória")),
            });
        }
    }
    ui.label(t("A ordem abaixo define a sequência das imagens."));
    let mut change = None;
    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
        for (index, path) in files.iter().enumerate() {
            ui.horizontal(|ui| {
                if icons::tool_button(ui, "Mover para cima", index > 0) {
                    change = Some((index, 0));
                }
                if icons::tool_button(ui, "Mover para baixo", index + 1 < files.len()) {
                    change = Some((index, 1));
                }
                if icons::tool_button(ui, "Remover da lista", true) {
                    change = Some((index, 2));
                }
                ui.label(path.name()).on_hover_text(path.description());
            });
        }
    });
    if let Some((index, action)) = change {
        match action {
            0 => files.swap(index, index - 1),
            1 => files.swap(index, index + 1),
            _ => {
                files.remove(index);
            }
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.radio_value(vertical, false, t("Horizontal"));
        ui.radio_value(vertical, true, t("Vertical"));
    });
    ui.horizontal(|ui| {
        ui.label(t("Espaçamento (px)"));
        ui.add(egui::TextEdit::singleline(gap).desired_width(90.0));
    });
    preferences::color_button(ui, &t("Cor do espaçamento e fundo"), color);
    ui.label(t("Mantém o tamanho original e centraliza imagens de tamanhos diferentes."));
    ui.label(t("O panorama abre como nova imagem. Use Salvar para gravar."));
    let parsed_gap = gap.trim().parse::<u32>().ok().filter(|n| *n <= 10000);
    if ui
        .add_enabled(files.len() >= 2 && parsed_gap.is_some(), egui::Button::new(t("Criar panorama")))
        .clicked()
    {
        let (files, vertical, gap, color) = (files.clone(), *vertical, parsed_gap.unwrap(), *color);
        app.background.busy = true;
        app.background.jobs.spawn(move || Message::Panorama(panorama::create(&files, vertical, gap, color)));
        outcome = Outcome::Close;
    }
    outcome
}
