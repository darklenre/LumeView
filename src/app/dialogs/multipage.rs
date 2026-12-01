//! The Create multipage document dialog: an ordered list of images that becomes a TIFF or PDF.

use super::Outcome;
use crate::{app::App, backend::Format, i18n::t, model};
use eframe::egui;
use std::path::PathBuf;

/// State of the Create multipage document dialog.
pub(crate) struct Multipage {
    files: Vec<PathBuf>,
    selected: Option<usize>,
    format: Format,
}

impl Multipage {
    pub(crate) fn new(current: Option<PathBuf>) -> Self {
        Self { files: current.into_iter().collect(), selected: None, format: Format::Tiff }
    }
}

/// Shows the list with its editing buttons; Create asks for the destination.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Multipage) -> Outcome {
    ui.set_width(520.0);
    ui.horizontal(|ui| {
        if ui.button(t("Add images")).clicked() {
            if let Some(paths) = crate::platform::file_dialog().pick_files() {
                state.files.extend(paths.into_iter().filter(|p| model::supported(p)));
            }
        }
        if let Some(path) = app.document.path.clone() {
            if ui.button(t("Add the open image")).clicked() {
                state.files.push(path);
            }
        }
        let selected = state.selected.filter(|&i| i < state.files.len());
        if ui.add_enabled(selected.is_some(), egui::Button::new(t("Remove"))).clicked() {
            if let Some(i) = selected {
                state.files.remove(i);
                state.selected = None;
            }
        }
        if ui.add_enabled(selected.is_some_and(|i| i > 0), egui::Button::new("▲")).clicked() {
            if let Some(i) = selected {
                state.files.swap(i, i - 1);
                state.selected = Some(i - 1);
            }
        }
        if ui
            .add_enabled(selected.is_some_and(|i| i + 1 < state.files.len()), egui::Button::new("▼"))
            .clicked()
        {
            if let Some(i) = selected {
                state.files.swap(i, i + 1);
                state.selected = Some(i + 1);
            }
        }
    });
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        if state.files.is_empty() {
            ui.weak(t("No images yet."));
        }
        for (index, path) in state.files.iter().enumerate() {
            let name = format!("{}. {}", index + 1, path.file_name().unwrap_or_default().to_string_lossy());
            if ui
                .selectable_label(state.selected == Some(index), name)
                .on_hover_text(path.display().to_string())
                .clicked()
            {
                state.selected = Some(index);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Format"));
        ui.radio_value(&mut state.format, Format::Tiff, "TIFF");
        ui.radio_value(&mut state.format, Format::Pdf, "PDF");
    });
    if ui.add_enabled(!state.files.is_empty(), egui::Button::new(t("Create"))).clicked() {
        app.create_document(state.files.clone(), state.format);
        return Outcome::Close;
    }
    Outcome::Keep
}
