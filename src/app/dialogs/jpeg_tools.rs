//! JPEG dialogs: lossless operations (Shift+J), comment and IPTC, and the EXIF date.

use super::Outcome;
use crate::{
    app::App,
    exif_edit::{self, DateChange},
    i18n::t,
    jpeg_meta,
    lossless::{Lossless, Transform},
};
use eframe::egui;

/// State of the lossless operations dialog.
pub(crate) struct LosslessDialog {
    op: Lossless,
    set_dpi: bool,
    dpi: u16,
    overwrite: bool,
    folder: bool,
}

impl Default for LosslessDialog {
    fn default() -> Self {
        Self { op: Lossless::default(), set_dpi: false, dpi: 300, overwrite: false, folder: false }
    }
}

pub(super) fn show_lossless(app: &mut App, ui: &mut egui::Ui, state: &mut LosslessDialog) -> Outcome {
    ui.set_width(460.0);
    ui.label(t("Transformation"));
    ui.horizontal_wrapped(|ui| {
        for (transform, label) in [
            (Transform::None, t("None")),
            (Transform::Auto, t("Upright by EXIF orientation")),
            (Transform::Rotate90, t("Rotate 90° clockwise")),
            (Transform::Rotate270, t("Rotate 90° counterclockwise")),
            (Transform::Rotate180, t("Rotate 180°")),
            (Transform::FlipHorizontal, t("Flip horizontally")),
            (Transform::FlipVertical, t("Flip vertically")),
        ] {
            ui.radio_value(&mut state.op.transform, transform, label);
        }
    });
    ui.checkbox(&mut state.op.trim, t("Trim the edges that cannot be transformed"));
    ui.separator();
    ui.checkbox(&mut state.op.optimize, t("Optimize (smaller file, same pixels)"));
    ui.checkbox(&mut state.op.progressive, t("Progressive"));
    ui.checkbox(&mut state.op.grayscale, t("Grayscale"));
    ui.checkbox(&mut state.op.strip, t("Remove all metadata (EXIF, comments, color profile)"));
    ui.horizontal(|ui| {
        ui.checkbox(&mut state.set_dpi, t("Set the resolution"));
        ui.add_enabled(state.set_dpi, egui::DragValue::new(&mut state.dpi).range(1..=4800).suffix(" DPI"));
    });
    ui.separator();
    ui.radio_value(&mut state.overwrite, false, t("Save a copy beside the original"));
    ui.radio_value(&mut state.overwrite, true, t("Replace the original"));
    ui.checkbox(&mut state.folder, t("Every JPEG in the folder"));
    let count = app.jpeg_targets(state.folder).len();
    ui.small(format!("{}: {count}", t("Files")));
    if ui.add_enabled(count > 0, egui::Button::new(t("Apply"))).clicked() {
        let op = Lossless { dpi: state.set_dpi.then_some(state.dpi), ..state.op };
        app.lossless_operations(op, state.overwrite, state.folder);
        return Outcome::Close;
    }
    Outcome::Keep
}

/// State of the comment and IPTC dialog.
pub(crate) struct JpegText {
    comment: String,
    fields: Vec<(u8, String)>,
    xmp: Option<String>,
    /// Write to every JPEG of the folder, only the fields filled in.
    folder: bool,
}

impl JpegText {
    /// The comment and IPTC fields of `jpeg`; keywords are joined with commas.
    pub(crate) fn new(jpeg: &[u8]) -> Self {
        let iptc = jpeg_meta::iptc(jpeg);
        let fields = jpeg_meta::IPTC_FIELDS
            .iter()
            .map(|(dataset, _)| {
                let values: Vec<&str> = iptc
                    .iter()
                    .filter(|(r, d, _)| *r == 2 && d == dataset)
                    .map(|(_, _, v)| v.as_str())
                    .collect();
                (*dataset, values.join(", "))
            })
            .collect();
        Self {
            comment: jpeg_meta::comment(jpeg).unwrap_or_default(),
            fields,
            xmp: jpeg_meta::xmp(jpeg),
            folder: false,
        }
    }
}

pub(super) fn show_text(app: &mut App, ui: &mut egui::Ui, state: &mut JpegText) -> Outcome {
    ui.set_width(520.0);
    ui.label(t("JPEG comment"));
    ui.add(egui::TextEdit::multiline(&mut state.comment).desired_rows(2).desired_width(f32::INFINITY));
    ui.separator();
    ui.label("IPTC");
    egui::Grid::new("iptc-fields").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        for ((_, name), (_, value)) in jpeg_meta::IPTC_FIELDS.iter().zip(state.fields.iter_mut()) {
            ui.label(t(name));
            ui.add(egui::TextEdit::singleline(value).desired_width(360.0));
            ui.end_row();
        }
    });
    ui.small(t("Separate keywords with commas."));
    if let Some(xmp) = &state.xmp {
        if ui.button(t("Copy from XMP")).clicked() {
            for (dataset, value) in jpeg_meta::xmp_to_iptc(xmp) {
                if let Some((_, field)) = state.fields.iter_mut().find(|(d, _)| *d == dataset) {
                    if dataset == 25 && !field.is_empty() {
                        field.push_str(", ");
                        field.push_str(&value);
                    } else {
                        *field = value;
                    }
                }
            }
        }
    }
    ui.separator();
    let count = app.jpeg_targets(true).len();
    if ui.checkbox(&mut state.folder, format!("{} ({count})", t("Every JPEG in the folder"))).changed()
        && state.folder
    {
        state.comment.clear();
        for (_, value) in &mut state.fields {
            value.clear();
        }
    }
    if state.folder {
        ui.small(t("Only the fields filled in are written; the others keep each file's values."));
    }
    if ui.button(t("Save")).clicked() {
        let mut iptc = Vec::new();
        for (dataset, value) in &state.fields {
            if *dataset == 25 {
                iptc.extend(
                    value.split(',').map(str::trim).filter(|k| !k.is_empty()).map(|k| (25, k.to_owned())),
                );
            } else {
                iptc.push((*dataset, value.clone()));
            }
        }
        app.write_jpeg_text(state.comment.clone(), iptc, state.folder);
        return Outcome::Close;
    }
    Outcome::Keep
}

/// State of the EXIF date dialog.
pub(crate) struct ExifDate {
    shift: bool,
    date: String,
    offset: [i64; 4],
    step_seconds: i64,
    folder: bool,
    file_date: bool,
}

impl ExifDate {
    /// Starts from the date taken of `jpeg`, or the file's modification date.
    pub(crate) fn new(jpeg: Option<&[u8]>, modified: Option<chrono::NaiveDateTime>) -> Self {
        let date = jpeg
            .and_then(exif_edit::date_taken)
            .or(modified)
            .unwrap_or_else(|| chrono::Local::now().naive_local());
        Self {
            shift: false,
            date: date.format("%Y:%m:%d %H:%M:%S").to_string(),
            offset: [0; 4],
            step_seconds: 0,
            folder: false,
            file_date: false,
        }
    }
}

pub(super) fn show_date(app: &mut App, ui: &mut egui::Ui, state: &mut ExifDate) -> Outcome {
    ui.set_width(460.0);
    ui.radio_value(&mut state.shift, false, t("Set the date and time"));
    ui.add_enabled_ui(!state.shift, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.date)
                    .desired_width(180.0)
                    .hint_text("YYYY:MM:DD HH:MM:SS"),
            );
            if ui.button(t("Now")).clicked() {
                state.date = chrono::Local::now().format("%Y:%m:%d %H:%M:%S").to_string();
            }
        });
        ui.horizontal(|ui| {
            ui.label(t("Each next file in the folder, later by"));
            ui.add(egui::DragValue::new(&mut state.step_seconds).range(0..=86_400).suffix(" s"));
        });
    });
    ui.radio_value(&mut state.shift, true, t("Shift the existing date"));
    ui.add_enabled_ui(state.shift, |ui| {
        ui.horizontal(|ui| {
            for (value, unit) in
                state.offset.iter_mut().zip([t("days"), t("hours"), t("minutes"), t("seconds")])
            {
                ui.add(egui::DragValue::new(value).range(-100_000..=100_000));
                ui.label(unit);
            }
        });
    });
    ui.separator();
    ui.checkbox(&mut state.folder, t("Every JPEG in the folder"));
    ui.checkbox(&mut state.file_date, t("Also set the file date to the new date"));
    let change = if state.shift {
        let [d, h, m, s] = state.offset;
        Some(DateChange::Shift(
            chrono::Duration::days(d)
                + chrono::Duration::hours(h)
                + chrono::Duration::minutes(m)
                + chrono::Duration::seconds(s),
        ))
    } else {
        exif_edit::parse_date(&state.date).map(DateChange::Set)
    };
    if change.is_none() {
        ui.small(t("Write the date as YYYY:MM:DD HH:MM:SS."));
    }
    let count = app.jpeg_targets(state.folder).len();
    ui.small(format!("{}: {count}", t("Files")));
    if ui.add_enabled(change.is_some() && count > 0, egui::Button::new(t("Apply"))).clicked() {
        if let Some(change) = change {
            app.change_exif_dates(
                change,
                state.folder,
                chrono::Duration::seconds(state.step_seconds),
                state.file_date,
            );
            return Outcome::Close;
        }
    }
    Outcome::Keep
}
