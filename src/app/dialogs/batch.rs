//! The batch conversion dialog: the list of images, the output folder and format, resizing,
//! edits applied to every image, renaming patterns and how the job runs.

use super::Outcome;
use crate::{
    app::{actions::BatchJob, App},
    backend::{Encoding, Format},
    batch, colors, effects,
    i18n::t,
    platform, selection, text_layer, text_style,
};
use eframe::egui;
use image::RgbaImage;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizeMode {
    Pixels,
    Percent,
    LongSide,
    ShortSide,
    Megapixels,
}

/// The edits offered for every image, applied in this order.
#[derive(Default)]
struct Edits {
    auto_levels: bool,
    corrections: bool,
    grayscale: bool,
    negative: bool,
    sharpen: bool,
    autocrop: bool,
    /// Clockwise quarter turns: 0, 90, 180 or 270.
    rotate: u16,
    flip_horizontal: bool,
    flip_vertical: bool,
    frame: bool,
    watermark: Option<PathBuf>,
    text: String,
}

/// State of the batch conversion dialog.
pub(crate) struct Batch {
    files: Vec<PathBuf>,
    selected: Option<usize>,
    subfolders: bool,
    dest: PathBuf,
    beside_source: bool,
    convert: bool,
    format: Format,
    quality: u8,
    preserve_ai: bool,
    resize: bool,
    mode: ResizeMode,
    width: String,
    height: String,
    proportional: bool,
    value: String,
    enlarge: bool,
    edits: Edits,
    rename: bool,
    pattern: String,
    start: String,
    step: String,
    replacements: [(String, String); 3],
    preview: Vec<String>,
    overwrite: bool,
    delete_originals: bool,
    keep_date: bool,
    threads: usize,
}

impl Batch {
    pub(crate) fn new(dest: PathBuf) -> Self {
        Self {
            files: Vec::new(),
            selected: None,
            subfolders: false,
            dest,
            beside_source: false,
            convert: true,
            format: Format::Webp,
            quality: 80,
            preserve_ai: false,
            resize: false,
            mode: ResizeMode::Pixels,
            width: "1920".into(),
            height: "1080".into(),
            proportional: true,
            value: "50".into(),
            enlarge: false,
            edits: Edits::default(),
            rename: false,
            pattern: "image_###".into(),
            start: "1".into(),
            step: "1".into(),
            replacements: Default::default(),
            preview: Vec::new(),
            overwrite: false,
            delete_originals: false,
            keep_date: false,
            threads: std::thread::available_parallelism().map_or(2, |n| n.get()).min(8),
        }
    }
    fn naming(&self) -> Option<batch::Naming> {
        let start = self.start.trim().parse().ok()?;
        let step = self.step.trim().parse().ok()?;
        Some(batch::Naming {
            pattern: self.pattern.clone(),
            start,
            step,
            replacements: self.replacements.iter().filter(|(f, _)| !f.is_empty()).cloned().collect(),
        })
    }
    fn resize_option(&self) -> Option<batch::Resize> {
        let number =
            |s: &str| s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
        let pixels = |s: &str| s.trim().parse::<u32>().ok().filter(|v| (1..=30000).contains(v));
        let resize = match self.mode {
            ResizeMode::Pixels => {
                batch::Resize::Pixels(pixels(&self.width)?, pixels(&self.height)?, self.proportional)
            }
            ResizeMode::Percent => batch::Resize::Percent(number(&self.value)?),
            ResizeMode::LongSide => batch::Resize::LongSide(pixels(&self.value)?),
            ResizeMode::ShortSide => batch::Resize::ShortSide(pixels(&self.value)?),
            ResizeMode::Megapixels => batch::Resize::Megapixels(number(&self.value)?),
        };
        resize.size(1000, 1000).map(|_| resize)
    }
}

/// Collects files and options and starts the batch job.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Batch) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.set_width(600.0);
    egui::ScrollArea::vertical().max_height(ui.ctx().screen_rect().height() * 0.7).show(ui, |ui| {
        input_list(app, ui, state);
        output_options(ui, state);
        egui::CollapsingHeader::new(t("Resize"))
            .default_open(state.resize)
            .show(ui, |ui| resize_options(ui, state));
        egui::CollapsingHeader::new(t("Edits applied to every image")).show(ui, |ui| edit_options(ui, state));
        egui::CollapsingHeader::new(t("Rename"))
            .default_open(state.rename)
            .show(ui, |ui| rename_options(ui, state));
        outcome = run_button(app, ui, state);
    });
    outcome
}

/// The list of images with its editing buttons.
fn input_list(app: &App, ui: &mut egui::Ui, state: &mut Batch) {
    ui.label(format!("{} {}", state.files.len(), t("images selected")));
    ui.horizontal_wrapped(|ui| {
        if ui.button(t("Add images")).clicked() {
            if let Some(f) = platform::file_dialog().pick_files() {
                state.files.extend(f);
            }
        }
        if ui.button(t("Add a folder")).clicked() {
            if let Some(folder) = platform::file_dialog().pick_folder() {
                state.files.extend(batch::images_in(&folder, state.subfolders));
            }
        }
        ui.checkbox(&mut state.subfolders, t("With subfolders"));
        if ui.button(t("Use images from current folder")).clicked() {
            state.files = app.document.files.clone();
        }
    });
    ui.horizontal_wrapped(|ui| {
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
        if ui.button(t("Sort by name")).clicked() {
            state.files.sort_by_cached_key(|p| crate::model::natural_key(&p.to_string_lossy()));
        }
        if ui.button(t("Clear the list")).clicked() {
            state.files.clear();
        }
        if ui.button(t("Load list")).clicked() {
            if let Some(list) = platform::file_dialog().add_filter("TXT", &["txt"]).pick_file() {
                state.files.extend(batch::read_list(&list).unwrap_or_default());
            }
        }
        if ui.add_enabled(!state.files.is_empty(), egui::Button::new(t("Save list"))).clicked() {
            if let Some(list) =
                platform::file_dialog().set_file_name("images.txt").add_filter("TXT", &["txt"]).save_file()
            {
                let text: String = state.files.iter().map(|p| format!("{}\n", p.display())).collect();
                let _ = std::fs::write(list, text);
            }
        }
    });
    egui::ScrollArea::vertical().id_salt("batch-files").max_height(120.0).show(ui, |ui| {
        for (index, path) in state.files.iter().enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if ui
                .selectable_label(state.selected == Some(index), name)
                .on_hover_text(path.display().to_string())
                .clicked()
            {
                state.selected = Some(index);
            }
        }
    });
    ui.separator();
}

/// Output folder, format and file handling.
fn output_options(ui: &mut egui::Ui, state: &mut Batch) {
    ui.checkbox(&mut state.beside_source, t("Save beside each source image"));
    if !state.beside_source {
        ui.horizontal(|ui| {
            if ui.button(t("Choose output folder")).clicked() {
                if let Some(p) = platform::file_dialog().pick_folder() {
                    state.dest = p;
                }
            }
            ui.add(egui::Label::new(format!("{}: {}", t("Destination"), state.dest.display())).truncate())
                .on_hover_text(state.dest.display().to_string());
        });
    }
    ui.checkbox(&mut state.convert, t("Convert images"));
    if state.convert {
        ui.horizontal(|ui| {
            ui.label(t("Format"));
            egui::ComboBox::from_id_salt("batch-format").selected_text(state.format.name()).show_ui(
                ui,
                |ui| {
                    for format in Format::ALL {
                        ui.selectable_value(&mut state.format, format, format.name());
                    }
                },
            );
        });
        ui.small(t("The format options are those last chosen in the Save dialog."));
    }
    ui.add(egui::Slider::new(&mut state.quality, 1..=100).text(t("Quality")));
    ui.add_enabled(
        state.convert && matches!(state.format, Format::Webp | Format::Jxl),
        egui::Checkbox::new(&mut state.preserve_ai, t("Preserve AI parameters (EXIF)")),
    );
    ui.checkbox(&mut state.overwrite, t("Replace existing files"));
    ui.checkbox(&mut state.delete_originals, t("Move the originals to the recycle bin afterwards"));
    ui.checkbox(&mut state.keep_date, t("Keep the original file date"));
    ui.separator();
}

/// Resize mode and its fields.
fn resize_options(ui: &mut egui::Ui, state: &mut Batch) {
    ui.checkbox(&mut state.resize, t("Batch resize"));
    if !state.resize {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (mode, label) in [
            (ResizeMode::Pixels, t("Pixels")),
            (ResizeMode::Percent, t("Percentage")),
            (ResizeMode::LongSide, t("Long side")),
            (ResizeMode::ShortSide, t("Short side")),
            (ResizeMode::Megapixels, t("Megapixels")),
        ] {
            ui.radio_value(&mut state.mode, mode, label);
        }
    });
    if state.mode == ResizeMode::Pixels {
        ui.horizontal(|ui| {
            ui.label(t("Width"));
            ui.add(egui::TextEdit::singleline(&mut state.width).desired_width(80.0));
            ui.label(t("Height"));
            ui.add(egui::TextEdit::singleline(&mut state.height).desired_width(80.0));
        });
        ui.checkbox(&mut state.proportional, t("Keep aspect ratio"));
    } else {
        ui.add(egui::TextEdit::singleline(&mut state.value).desired_width(80.0));
    }
    ui.checkbox(&mut state.enlarge, t("Also enlarge smaller images"));
}

/// The edits applied to every image.
fn edit_options(ui: &mut egui::Ui, state: &mut Batch) {
    let edits = &mut state.edits;
    ui.checkbox(&mut edits.auto_levels, t("Auto-adjust colors"));
    ui.checkbox(&mut edits.corrections, t("Color corrections (as last set in the Effects dialog)"));
    ui.checkbox(&mut edits.grayscale, t("Black and white"));
    ui.checkbox(&mut edits.negative, t("Negative"));
    ui.checkbox(&mut edits.sharpen, t("Sharpen"));
    ui.checkbox(&mut edits.autocrop, t("Auto crop borders"));
    ui.horizontal(|ui| {
        ui.label(t("Rotate"));
        for degrees in [0, 90, 180, 270] {
            ui.radio_value(&mut edits.rotate, degrees, format!("{degrees}°"));
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut edits.flip_horizontal, t("Flip horizontally"));
        ui.checkbox(&mut edits.flip_vertical, t("Flip vertically"));
    });
    ui.checkbox(&mut edits.frame, t("Border / frame (as last set in the Transform dialog)"));
    ui.horizontal(|ui| {
        let mut on = edits.watermark.is_some();
        if ui.checkbox(&mut on, t("Watermark image")).changed() {
            edits.watermark = if on {
                platform::file_dialog().add_filter(t("Images"), &["png", "webp", "jpg", "jpeg"]).pick_file()
            } else {
                None
            };
        }
        if let Some(path) = &edits.watermark {
            ui.small(path.file_name().unwrap_or_default().to_string_lossy());
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Text in the corner"));
        ui.add(egui::TextEdit::singleline(&mut edits.text).desired_width(260.0).hint_text("$F · $E"));
    });
}

/// Pattern, counter and replacements, with a preview of the first names.
fn rename_options(ui: &mut egui::Ui, state: &mut Batch) {
    ui.checkbox(&mut state.rename, t("Batch rename"));
    if !state.rename {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(t("Pattern"));
        ui.add(egui::TextEdit::singleline(&mut state.pattern).desired_width(220.0));
    });
    ui.small(t("$N original name, # digits of the counter (### = 001), $E date taken, $D today."));
    ui.horizontal(|ui| {
        ui.label(t("Starting number"));
        ui.add(egui::TextEdit::singleline(&mut state.start).desired_width(70.0));
        ui.label(t("Step"));
        ui.add(egui::TextEdit::singleline(&mut state.step).desired_width(50.0));
    });
    for (find, replace) in &mut state.replacements {
        ui.horizontal(|ui| {
            ui.label(t("Replace"));
            ui.add(egui::TextEdit::singleline(find).desired_width(120.0));
            ui.label(t("with"));
            ui.add(egui::TextEdit::singleline(replace).desired_width(120.0));
        });
    }
    if ui.button(t("Test the names")).clicked() {
        state.preview = match state.naming() {
            Some(naming) => state
                .files
                .iter()
                .take(8)
                .enumerate()
                .map(|(n, p)| {
                    let extension = if state.convert {
                        state.format.ext().to_owned()
                    } else {
                        p.extension().unwrap_or_default().to_string_lossy().into_owned()
                    };
                    let name = naming.filename(n, p, &extension).unwrap_or_else(|e| e.user_message());
                    format!("{} → {name}", p.file_name().unwrap_or_default().to_string_lossy())
                })
                .collect(),
            None => vec![t("Invalid name or numbering.")],
        };
    }
    for line in &state.preview {
        ui.small(line);
    }
    ui.small(t(if state.convert || state.resize {
        "Numbering applies to exported files; originals are preserved."
    } else {
        "Without conversion, renames original files in their own folder and keeps their extensions."
    }));
}

/// The edits as functions on each image and its path.
fn build_edits(app: &App, edits: &Edits) -> Result<Vec<batch::Edit>, crate::error::Error> {
    let mut out: Vec<batch::Edit> = Vec::new();
    let effect = |kind: effects::Effect| app.edits.effects[effects::position(&app.edits.effects, kind)];
    if edits.auto_levels {
        out.push(Arc::new(|image, _| colors::auto_levels(image)));
    }
    if edits.corrections {
        let corrections = effect(effects::Effect::Corrections(Default::default()));
        out.push(Arc::new(move |image, _| effects::apply(image, corrections)));
    }
    for (on, kind) in
        [(edits.grayscale, effects::Effect::Grayscale), (edits.negative, effects::Effect::Negative)]
    {
        if on {
            out.push(Arc::new(move |image, _| effects::apply(image, kind)));
        }
    }
    if edits.sharpen {
        let sharpen = effect(effects::Effect::Sharpen(0));
        out.push(Arc::new(move |image, _| effects::apply(image, sharpen)));
    }
    if edits.autocrop {
        out.push(Arc::new(|image, _| match selection::auto_crop(image, 16) {
            Some(c) => image::imageops::crop_imm(image, c.x, c.y, c.w, c.h).to_image(),
            None => image.clone(),
        }));
    }
    match edits.rotate {
        90 => out.push(Arc::new(|image, _| image::imageops::rotate90(image))),
        180 => out.push(Arc::new(|image, _| image::imageops::rotate180(image))),
        270 => out.push(Arc::new(|image, _| image::imageops::rotate270(image))),
        _ => {}
    }
    if edits.flip_horizontal {
        out.push(Arc::new(|image, _| image::imageops::flip_horizontal(image)));
    }
    if edits.flip_vertical {
        out.push(Arc::new(|image, _| image::imageops::flip_vertical(image)));
    }
    if edits.frame {
        let frame = app.edits.geometry[super::geometry::FRAME];
        out.push(Arc::new(move |image, _| frame.apply(image)));
    }
    if let Some(path) = &edits.watermark {
        let mark = Arc::new(
            image::open(path)
                .map_err(|e| crate::error::Error::Detailed {
                    message: "Could not open the image.",
                    detail: e.to_string(),
                })?
                .to_rgba8(),
        );
        out.push(Arc::new(move |image, _| {
            crate::geometry::watermark(image, &mark, [2, 2], (20, 20), 100.0, 60.0)
        }));
    }
    if !edits.text.trim().is_empty() {
        let font = text_layer::fonts()
            .into_iter()
            .find_map(|(_, path)| {
                std::fs::read(path).ok().and_then(|bytes| ab_glyph::FontArc::try_from_vec(bytes).ok())
            })
            .ok_or(crate::error::Error::Message("Choose a font file."))?;
        let text = edits.text.clone();
        out.push(Arc::new(move |image, path| corner_text(image, path, &font, &text)));
    }
    Ok(out)
}

/// `image` with `text` (its placeholders filled for `path`) in a dark box at the lower left.
fn corner_text(image: &RgbaImage, path: &Path, font: &ab_glyph::FontArc, text: &str) -> RgbaImage {
    let values = text_style::Placeholders {
        file: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        folder: path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
        width: image.width(),
        height: image.height(),
        taken: crate::model::date_taken(path).unwrap_or_default(),
    };
    let size = (image.height() as f32 / 30.0).clamp(12.0, 200.0);
    let style = text_style::Style {
        background: text_style::Background::Box,
        background_color: [0, 0, 0],
        background_opacity: 55.0,
        ..text_style::Style::default()
    };
    let Ok(Some(label)) =
        text_layer::raster_styled(font, &text_style::expand(text, &values), size, [255, 255, 255], &style)
    else {
        return image.clone();
    };
    let mut result = image.clone();
    let margin = (size * 0.6) as i64;
    let y = i64::from(image.height()) - i64::from(label.height()) - margin;
    image::imageops::overlay(&mut result, &label, margin, y);
    result
}

/// Validates the options and starts the job.
fn run_button(app: &mut App, ui: &mut egui::Ui, state: &mut Batch) -> Outcome {
    ui.separator();
    ui.add(egui::Slider::new(&mut state.threads, 1..=16).text(t("Images processed at once")));
    let resize = state.resize.then(|| state.resize_option()).flatten();
    let naming = state.rename.then(|| state.naming()).flatten();
    let has_edits = state.edits.auto_levels
        || state.edits.corrections
        || state.edits.grayscale
        || state.edits.negative
        || state.edits.sharpen
        || state.edits.autocrop
        || state.edits.rotate != 0
        || state.edits.flip_horizontal
        || state.edits.flip_vertical
        || state.edits.frame
        || state.edits.watermark.is_some()
        || !state.edits.text.trim().is_empty();
    let writes = state.convert || state.resize || has_edits;
    let valid = !state.files.is_empty()
        && (writes || state.rename)
        && (!writes || state.beside_source || state.dest.is_dir())
        && (!state.rename || naming.is_some())
        && (!state.resize || resize.is_some());
    if ui.add_enabled(valid, egui::Button::new(t("Run batch"))).clicked() {
        let edits = match build_edits(app, &state.edits) {
            Ok(edits) => edits,
            Err(error) => {
                app.fail(error);
                return Outcome::Keep;
            }
        };
        let encoding = Encoding { quality: state.quality, ..app.settings.encoding };
        app.start_batch(BatchJob {
            files: state.files.clone(),
            dest: (!state.beside_source).then(|| state.dest.clone()),
            format: if state.convert { state.format } else { Format::Png },
            encoding,
            resize,
            enlarge: state.enlarge,
            naming,
            convert: state.convert,
            preserve_ai: state.preserve_ai,
            edits,
            overwrite: state.overwrite,
            delete_originals: state.delete_originals,
            keep_date: state.keep_date,
            threads: state.threads,
        });
        return Outcome::Close;
    }
    Outcome::Keep
}
