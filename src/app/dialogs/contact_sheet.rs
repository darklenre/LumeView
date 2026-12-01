//! The Contact sheet dialog: pages of thumbnails with names and a title, saved as images.

use super::Outcome;
use crate::{app::App, backend::Format, i18n::t, platform, sheets, text_layer, text_style};
use eframe::egui;
use std::path::PathBuf;

/// Page sizes: name, width and height in millimetres.
const PAGES: [(&str, f32, f32); 4] =
    [("A4", 210.0, 297.0), ("A3", 297.0, 420.0), ("Letter", 215.9, 279.4), ("10 × 15 cm", 100.0, 150.0)];

/// State of the Contact sheet dialog.
pub(crate) struct ContactSheet {
    files: Vec<PathBuf>,
    columns: u32,
    rows: u32,
    page: usize,
    landscape: bool,
    dpi: u32,
    names: bool,
    title: String,
    format: Format,
}

impl ContactSheet {
    pub(crate) fn new(files: Vec<PathBuf>) -> Self {
        Self {
            files,
            columns: 4,
            rows: 5,
            page: 0,
            landscape: false,
            dpi: 150,
            names: true,
            title: t("Contact sheet"),
            format: Format::Jpeg,
        }
    }
    fn layout(&self) -> sheets::SheetLayout {
        let (_, w, h) = PAGES[self.page];
        let (w, h) = if self.landscape { (h, w) } else { (w, h) };
        let px = |mm: f32| (mm / 25.4 * self.dpi as f32).round() as u32;
        let (width, height) = (px(w), px(h));
        sheets::SheetLayout {
            width,
            height,
            columns: self.columns,
            rows: self.rows,
            margin: px(10.0),
            spacing: px(4.0),
            caption: if self.names { px(5.0) } else { 0 },
            header: if self.title.trim().is_empty() { 0 } else { px(10.0) },
        }
    }
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut ContactSheet) -> Outcome {
    ui.set_width(460.0);
    ui.label(format!("{}: {}", t("Images"), state.files.len()));
    ui.add(egui::Slider::new(&mut state.columns, 1..=12).text(t("Columns")));
    ui.add(egui::Slider::new(&mut state.rows, 1..=15).text(t("Rows")));
    ui.horizontal(|ui| {
        ui.label(t("Page"));
        for (index, (name, _, _)) in PAGES.iter().enumerate() {
            ui.radio_value(&mut state.page, index, *name);
        }
        ui.checkbox(&mut state.landscape, t("Landscape"));
    });
    ui.add(egui::Slider::new(&mut state.dpi, 72..=600).suffix(" DPI").text(t("Resolution")));
    ui.checkbox(&mut state.names, t("File names under the thumbnails"));
    ui.horizontal(|ui| {
        ui.label(t("Title"));
        ui.add(egui::TextEdit::singleline(&mut state.title).desired_width(240.0));
    });
    ui.horizontal(|ui| {
        ui.label(t("Format"));
        for format in [Format::Jpeg, Format::Png, Format::Pdf] {
            ui.radio_value(&mut state.format, format, format.name());
        }
    });
    let layout = state.layout();
    let pages = state.files.len().div_ceil(layout.per_page());
    ui.small(format!("{} × {} px · {} {pages}", layout.width, layout.height, t("pages:")));
    if ui.add_enabled(pages > 0, egui::Button::new(t("Create"))).clicked() {
        if let Some(folder) = platform::file_dialog().pick_folder() {
            let (files, title, format) = (state.files.clone(), state.title.clone(), state.format);
            let quality = app.settings.save_quality;
            app.run_export(move || {
                let font = text_layer::fonts().into_iter().find_map(|(_, path)| {
                    std::fs::read(path).ok().and_then(|b| ab_glyph::FontArc::try_from_vec(b).ok())
                });
                let label = |text: &str, size: f32| {
                    let font = font.as_ref()?;
                    text_layer::raster_styled(font, text, size, [30, 30, 30], &text_style::Style::default())
                        .ok()
                        .flatten()
                };
                let pages = sheets::contact_sheets(&files, layout, [255, 255, 255, 255], &title, &label);
                for (index, page) in pages.iter().enumerate() {
                    let dest = folder.join(format!("contact_sheet_{:02}.{}", index + 1, format.ext()));
                    crate::backend::export_new(page, &dest, format, quality)?;
                }
                Ok(())
            });
            return Outcome::Close;
        }
    }
    Outcome::Keep
}
