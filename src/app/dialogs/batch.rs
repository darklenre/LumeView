//! The batch conversion dialog.

use super::Outcome;
use crate::{
    app::{actions::BatchJob, App},
    backend::Format,
    batch,
    i18n::t,
    platform,
};
use eframe::egui;
use std::path::PathBuf;

/// State of the batch conversion dialog.
pub(crate) struct Batch {
    pub(crate) files: Vec<PathBuf>,
    /// Output folder.
    pub(crate) dest: PathBuf,
    pub(crate) format: Format,
    pub(crate) quality: u8,
    pub(crate) resize: bool,
    pub(crate) width: String,
    pub(crate) height: String,
    pub(crate) proportional: bool,
    /// Resize by `percent` instead of `width` and `height`.
    pub(crate) percentage: bool,
    pub(crate) percent: String,
    pub(crate) rename: bool,
    /// Base name for numbered output files.
    pub(crate) name: String,
    pub(crate) digits: String,
    pub(crate) start: String,
    pub(crate) convert: bool,
    pub(crate) preserve_ai: bool,
}

/// Collects files and options and starts the batch job.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Batch) -> Outcome {
    let mut outcome = Outcome::Keep;
    ui.set_width(620.0);
    egui::ScrollArea::vertical().max_height(500.0).show(ui, |ui| {
        sources_and_format(app, ui, state);
        resize_options(ui, state);
        rename_options(ui, state);
        outcome = run_button(app, ui, state);
    });
    outcome
}

/// Input files, output folder, target format, quality and AI-metadata options.
fn sources_and_format(app: &App, ui: &mut egui::Ui, state: &mut Batch) {
    let Batch { files, dest, format, quality, convert, preserve_ai, .. } = state;
    ui.label(format!("{} {}", files.len(), t("imagens selecionadas")));
    if ui.button(t("Selecionar imagens")).clicked() {
        if let Some(f) = platform::file_dialog().pick_files() {
            *files = f;
        }
    }
    if ui.button(t("Usar imagens da pasta atual")).clicked() {
        *files = app.document.files.clone();
    }
    ui.label(format!("{}: {}", t("Destino"), dest.display()));
    if ui.button(t("Escolher pasta de saída")).clicked() {
        if let Some(p) = platform::file_dialog().pick_folder() {
            *dest = p;
        }
    }
    ui.checkbox(convert, t("Converter imagens"));
    if *convert {
        ui.horizontal(|ui| {
            ui.radio_value(format, Format::Jpeg, "JPEG");
            ui.radio_value(format, Format::Webp, "WebP");
            ui.radio_value(format, Format::Png, "PNG");
            ui.radio_value(format, Format::Jxl, "JPEG XL");
        });
    }
    ui.add(egui::Slider::new(quality, 1..=100).text(t("Qualidade")));
    ui.add_enabled(
        *convert && matches!(*format, Format::Webp | Format::Jxl),
        egui::Checkbox::new(preserve_ai, t("Preservar parâmetros de IA (EXIF)")),
    );
}

/// Resize mode and its pixel or percentage fields.
fn resize_options(ui: &mut egui::Ui, state: &mut Batch) {
    let Batch { resize, width, height, proportional, percentage, percent, convert, .. } = state;
    ui.checkbox(resize, t("Redimensionar em lote"));
    if *resize {
        ui.horizontal(|ui| {
            ui.radio_value(percentage, false, t("Pixels"));
            ui.radio_value(percentage, true, t("Porcentagem"));
        });
        if *percentage {
            ui.horizontal(|ui| {
                ui.label("%");
                ui.add(egui::TextEdit::singleline(percent).desired_width(80.0));
            });
            ui.small(t("50% reduz largura e altura pela metade."));
        } else {
            ui.horizontal(|ui| {
                ui.label(t("Largura"));
                ui.add(egui::TextEdit::singleline(width).desired_width(80.0));
                ui.label(t("Altura"));
                ui.add(egui::TextEdit::singleline(height).desired_width(80.0));
            });
            ui.checkbox(proportional, t("Manter proporção"));
            ui.small(t("Com proporção mantida, as dimensões são os limites da imagem final."));
        }
    }
    if !*convert && *resize {
        ui.small(t("Mantém o formato original e salva cópias na pasta de saída."));
    }
}

/// Numbered renaming fields.
fn rename_options(ui: &mut egui::Ui, state: &mut Batch) {
    let Batch { rename, name, digits, start, convert, resize, .. } = state;
    ui.separator();
    ui.checkbox(rename, t("Renomear em lote"));
    if *rename {
        ui.horizontal(|ui| {
            ui.label(t("Nome base"));
            ui.add(egui::TextEdit::singleline(name).desired_width(200.0));
        });
        ui.horizontal(|ui| {
            ui.label(t("Número de dígitos"));
            ui.add(egui::TextEdit::singleline(digits).desired_width(55.0));
            ui.label(t("Número inicial"));
            ui.add(egui::TextEdit::singleline(start).desired_width(100.0));
        });
        ui.small(t(if *convert || *resize {
            "A numeração será aplicada aos arquivos exportados; originais preservados."
        } else {
            "Sem conversão, renomeia os arquivos originais na própria pasta e mantém a extensão."
        }));
    }
}

/// Validates the options, previews the first output name and starts the job when confirmed.
fn run_button(app: &mut App, ui: &mut egui::Ui, state: &mut Batch) -> Outcome {
    let Batch {
        files,
        dest,
        format,
        quality,
        resize,
        width,
        height,
        proportional,
        percentage,
        percent,
        rename,
        name,
        digits,
        start,
        convert,
        preserve_ai,
    } = state;
    let mut outcome = Outcome::Keep;
    let dimensions =
        width.trim().parse::<u32>().ok().zip(height.trim().parse::<u32>().ok()).filter(|(w, h)| {
            *w > 0 && *h > 0 && *w <= 30000 && *h <= 30000 && u64::from(*w) * u64::from(*h) <= 100_000_000
        });
    let scale = percent
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|p| p.is_finite() && *p > 0.0 && *p <= 1000.0);
    let resize_option = if *percentage {
        scale.map(batch::Resize::Percent)
    } else {
        dimensions.map(|(w, h)| batch::Resize::Pixels(w, h, *proportional))
    };
    let naming = digits
        .trim()
        .parse::<usize>()
        .ok()
        .zip(start.trim().parse::<u64>().ok())
        .map(|(digits, start)| batch::Naming { base: name.clone(), digits, start })
        .filter(|n| n.filename(files.len().saturating_sub(1), format.ext()).is_ok());
    if let Some(naming) = naming.as_ref().filter(|_| *rename) {
        let extension = if *convert {
            format.ext().to_owned()
        } else {
            files
                .first()
                .and_then(|p| p.extension())
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_else(|| "jpg".into())
        };
        ui.label(naming.filename(0, &extension).unwrap_or_default());
    }
    let valid = !files.is_empty()
        && (*convert || *resize || *rename)
        && (!(*convert || *resize) || dest.is_dir())
        && (!*rename || naming.is_some())
        && (!*resize || resize_option.is_some());
    if ui.add_enabled(valid, egui::Button::new(t("Executar lote"))).clicked() {
        app.start_batch(BatchJob {
            files: files.clone(),
            dest: dest.clone(),
            format: *format,
            quality: *quality,
            resize: if *resize { resize_option } else { None },
            naming: if *rename { naming } else { None },
            convert: *convert,
            preserve_ai: *preserve_ai,
        });
        outcome = Outcome::Close;
    }
    outcome
}
