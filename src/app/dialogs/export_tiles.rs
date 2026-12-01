//! The Export image tiles dialog: splits the image into columns and rows and writes each tile
//! to its own file in a chosen folder.

use super::Outcome;
use crate::{app::App, backend::Format, i18n::t};
use eframe::egui;

/// State of the Export image tiles dialog.
pub(crate) struct ExportTiles {
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) overlap: u32,
    pub(crate) format: Format,
}

impl Default for ExportTiles {
    fn default() -> Self {
        Self { columns: 3, rows: 3, overlap: 0, format: Format::Png }
    }
}

/// Asks for the folder on Export and writes the tiles in the background.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut ExportTiles) -> Outcome {
    let (w, h) = app.dimensions();
    ui.add(egui::Slider::new(&mut state.columns, 1..=20).text(t("Columns")));
    ui.add(egui::Slider::new(&mut state.rows, 1..=20).text(t("Rows")));
    ui.add(egui::Slider::new(&mut state.overlap, 0..=200).suffix(" px").text(t("Overlap")));
    ui.horizontal(|ui| {
        ui.label(t("Format"));
        for format in [Format::Png, Format::Jpeg, Format::Webp] {
            ui.radio_value(&mut state.format, format, format.coder().to_uppercase());
        }
    });
    ui.small(format!(
        "{} · {} × {} px",
        t("Each tile"),
        w / state.columns.max(1) + 2 * state.overlap,
        h / state.rows.max(1) + 2 * state.overlap
    ));
    if ui.button(t("Export")).clicked() {
        let (columns, rows, overlap, format) = (state.columns, state.rows, state.overlap, state.format);
        app.export_tiles(columns, rows, overlap, format);
        return Outcome::Close;
    }
    Outcome::Keep
}
