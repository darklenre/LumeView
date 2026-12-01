//! The EXIF window: every EXIF field of the open file, with a filter and links to maps for the
//! GPS position. It stays open beside the image and follows navigation.

use crate::{app::App, exif_edit, i18n::t};
use eframe::egui;
use std::path::PathBuf;

/// Fields shown when only the common ones are asked for.
const COMMON: [exif::Tag; 14] = [
    exif::Tag::Make,
    exif::Tag::Model,
    exif::Tag::LensModel,
    exif::Tag::DateTimeOriginal,
    exif::Tag::ExposureTime,
    exif::Tag::FNumber,
    exif::Tag::PhotographicSensitivity,
    exif::Tag::FocalLength,
    exif::Tag::FocalLengthIn35mmFilm,
    exif::Tag::ExposureBiasValue,
    exif::Tag::Flash,
    exif::Tag::WhiteBalance,
    exif::Tag::Orientation,
    exif::Tag::Software,
];

/// One EXIF field: its tag, name and displayed value.
type Row = (exif::Tag, String, String);

/// The EXIF fields read for one file.
pub(crate) struct ExifView {
    path: Option<PathBuf>,
    rows: Vec<Row>,
    gps: Option<(f64, f64)>,
    pub(crate) filter: String,
    pub(crate) common: bool,
}

impl Default for ExifView {
    fn default() -> Self {
        Self { path: None, rows: Vec::new(), gps: None, filter: String::new(), common: true }
    }
}

fn read(path: &std::path::Path) -> (Vec<Row>, Option<(f64, f64)>) {
    let Ok(file) = std::fs::File::open(path) else {
        return (Vec::new(), None);
    };
    let Ok(exif) = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)) else {
        return (Vec::new(), None);
    };
    let rows = exif
        .fields()
        .filter(|f| f.ifd_num == exif::In::PRIMARY && f.tag != exif::Tag::MakerNote)
        .map(|f| (f.tag, f.tag.to_string(), f.display_value().with_unit(&exif).to_string()))
        .collect();
    let gps = std::fs::read(path).ok().and_then(|bytes| exif_edit::gps(&bytes));
    (rows, gps)
}

impl App {
    /// Shows the EXIF window while it is open.
    pub(crate) fn exif_window(&mut self, ctx: &egui::Context) {
        let Some(view) = &mut self.chrome.exif else {
            return;
        };
        if view.path != self.document.path {
            view.path = self.document.path.clone();
            (view.rows, view.gps) = view.path.as_deref().map(read).unwrap_or_default();
        }
        let mut open = true;
        egui::Window::new("EXIF")
            .open(&mut open)
            .default_width(380.0)
            .default_height(420.0)
            .default_pos(ctx.screen_rect().right_top() + egui::vec2(-400.0, 70.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut view.filter)
                            .hint_text(t("Filter"))
                            .desired_width(150.0),
                    );
                    ui.checkbox(&mut view.common, t("Common fields only"));
                });
                if let Some((latitude, longitude)) = view.gps {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("GPS {latitude:.5}, {longitude:.5}"));
                        for (name, url) in exif_edit::map_links(latitude, longitude) {
                            ui.hyperlink_to(name, url);
                        }
                    });
                }
                ui.separator();
                let filter = view.filter.to_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if view.rows.is_empty() {
                        ui.weak(t("No EXIF data."));
                    }
                    egui::Grid::new("exif-rows").num_columns(2).striped(true).show(ui, |ui| {
                        for (tag, name, value) in &view.rows {
                            if view.common && !COMMON.contains(tag) {
                                continue;
                            }
                            if !filter.is_empty()
                                && !format!("{name} {value}").to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            ui.label(name);
                            ui.add(egui::Label::new(value).wrap());
                            ui.end_row();
                        }
                    });
                });
            });
        if !open {
            self.chrome.exif = None;
        }
    }
}
