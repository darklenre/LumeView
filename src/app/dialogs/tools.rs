//! Dialogs of external tools: screen capture, text recognition and the print layout.

use super::Outcome;
use crate::{
    app::App,
    i18n::t,
    platform,
    print_layout::{Layout, Orientation, Scale, PAPERS},
};
use eframe::egui;
use std::path::PathBuf;

/// State of the Capture dialog.
pub(crate) struct Capture {
    interactive: bool,
    delay: f32,
    hide: bool,
    folder: Option<PathBuf>,
}

impl Default for Capture {
    fn default() -> Self {
        Self { interactive: true, delay: 0.0, hide: true, folder: None }
    }
}

pub(super) fn show_capture(app: &mut App, ui: &mut egui::Ui, state: &mut Capture) -> Outcome {
    ui.set_width(420.0);
    ui.radio_value(&mut state.interactive, true, t("Choose the screen, a window or a region"));
    ui.radio_value(&mut state.interactive, false, t("The whole screen"));
    ui.add(egui::Slider::new(&mut state.delay, 0.0..=30.0).step_by(1.0).suffix(" s").text(t("Delay")));
    ui.checkbox(&mut state.hide, t("Hide LumeView during the capture"));
    ui.horizontal(|ui| {
        let mut save = state.folder.is_some();
        if ui.checkbox(&mut save, t("Also save it in a folder")).changed() {
            state.folder = if save { platform::file_dialog().pick_folder() } else { None };
        }
        if let Some(folder) = &state.folder {
            ui.add(egui::Label::new(folder.display().to_string()).truncate());
        }
    });
    if ui.button(t("Capture")).clicked() {
        let ctx = ui.ctx().clone();
        app.capture(&ctx, state.interactive, state.delay, state.hide, state.folder.clone());
        return Outcome::Close;
    }
    Outcome::Keep
}

/// State of the text recognition dialog.
pub(crate) struct Ocr {
    languages: Vec<String>,
    language: String,
    pub(crate) text: String,
}

impl Ocr {
    pub(crate) fn new() -> Self {
        let languages = crate::app::actions::ocr_languages();
        let preferred = match crate::platform::system_locale().unwrap_or_default().get(..2).unwrap_or("") {
            "pt" => "por",
            "es" => "spa",
            "fr" => "fra",
            "de" => "deu",
            "it" => "ita",
            "ja" => "jpn",
            _ => "eng",
        };
        let language =
            languages.iter().find(|l| *l == preferred).or(languages.first()).cloned().unwrap_or_default();
        Self { languages, language, text: String::new() }
    }
}

pub(super) fn show_ocr(app: &mut App, ui: &mut egui::Ui, state: &mut Ocr) -> Outcome {
    ui.set_width(520.0);
    if state.languages.is_empty() {
        ui.colored_label(ui.visuals().warn_fg_color, t("Text recognition needs Tesseract."));
    }
    ui.horizontal(|ui| {
        ui.label(t("Language"));
        egui::ComboBox::from_id_salt("ocr-language").selected_text(&state.language).show_ui(ui, |ui| {
            for language in &state.languages {
                ui.selectable_value(&mut state.language, language.clone(), language);
            }
        });
        if ui.add_enabled(!app.background.busy, egui::Button::new(t("Recognize"))).clicked() {
            state.text.clear();
            app.recognize_text(state.language.clone());
        }
    });
    if app.edits.selection.is_some() {
        ui.small(t("Only the selection is read."));
    }
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        ui.add(egui::TextEdit::multiline(&mut state.text).desired_rows(12).desired_width(f32::INFINITY));
    });
    if ui.add_enabled(!state.text.is_empty(), egui::Button::new(t("Copy the text"))).clicked() {
        ui.ctx().copy_text(state.text.clone());
    }
    Outcome::Keep
}

/// State of the Print dialog.
pub(crate) struct PrintSetup {
    layout: Layout,
    mode: usize,
    dpi: f32,
    percent: f32,
    selection: bool,
    all_pages: bool,
    header: String,
    footer: String,
    preview: Option<egui::TextureHandle>,
    previewed: Option<Layout>,
}

impl Default for PrintSetup {
    fn default() -> Self {
        Self {
            layout: Layout::default(),
            mode: 0,
            dpi: 300.0,
            percent: 100.0,
            selection: false,
            all_pages: false,
            header: String::new(),
            footer: String::new(),
            preview: None,
            previewed: None,
        }
    }
}

pub(super) fn show_print(app: &mut App, ui: &mut egui::Ui, state: &mut PrintSetup) -> Outcome {
    ui.set_width(560.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(300.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Paper"));
                for (index, (name, _, _)) in PAPERS.iter().enumerate() {
                    ui.radio_value(&mut state.layout.paper, index, *name);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Orientation"));
                ui.radio_value(&mut state.layout.orientation, Orientation::Auto, t("Automatic"));
                ui.radio_value(&mut state.layout.orientation, Orientation::Portrait, t("Portrait"));
                ui.radio_value(&mut state.layout.orientation, Orientation::Landscape, t("Landscape"));
            });
            ui.label(t("Size"));
            ui.radio_value(&mut state.mode, 0, t("Fit to the page"));
            ui.radio_value(&mut state.mode, 1, t("Fill the page (crop)"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut state.mode, 2, t("Original size at"));
                ui.add(egui::DragValue::new(&mut state.dpi).range(30.0..=1200.0).suffix(" DPI"));
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut state.mode, 3, t("Scale"));
                ui.add(egui::DragValue::new(&mut state.percent).range(5.0..=100.0).suffix("%"));
            });
            ui.add(egui::Slider::new(&mut state.layout.margin, 0.0..=40.0).suffix(" mm").text(t("Margins")));
            ui.checkbox(&mut state.layout.centered, t("Centered"));
            ui.add_enabled(
                app.edits.selection.is_some() && !state.all_pages,
                egui::Checkbox::new(&mut state.selection, t("Print only the selection")),
            );
            if app.multipage() {
                let label = format!("{} ({})", t("Print every page"), app.document.pages);
                ui.checkbox(&mut state.all_pages, label);
            }
            ui.horizontal(|ui| {
                ui.label(t("Header"));
                ui.add(egui::TextEdit::singleline(&mut state.header).desired_width(200.0).hint_text("$F"));
            });
            ui.horizontal(|ui| {
                ui.label(t("Footer"));
                ui.add(egui::TextEdit::singleline(&mut state.footer).desired_width(200.0).hint_text("$D"));
            });
        });
        state.layout.scale = match state.mode {
            1 => Scale::Fill,
            2 => Scale::Dpi(state.dpi),
            3 => Scale::Percent(state.percent),
            _ => Scale::Fit,
        };
        if let Some(image) = &app.document.image {
            if state.previewed.as_ref() != Some(&state.layout) || state.preview.is_none() {
                let small = crate::pixels::fit_within(&**image, 600, 600);
                let factor = small.width() as f32 / image.width() as f32;
                let mut layout = state.layout.clone();
                layout.dpi = 40.0;
                if let Scale::Dpi(dpi) = layout.scale {
                    layout.scale = Scale::Dpi(dpi * factor);
                }
                let page = crate::print_layout::render(&small, &layout, None, None);
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [page.width() as usize, page.height() as usize],
                    page.as_raw(),
                );
                state.preview =
                    Some(ui.ctx().load_texture("print-preview", color, egui::TextureOptions::LINEAR));
                state.previewed = Some(state.layout.clone());
            }
            if let Some(preview) = &state.preview {
                let size = preview.size_vec2();
                let fit = (230.0 / size.x).min(300.0 / size.y);
                let (rect, _) = ui.allocate_exact_size(size * fit, egui::Sense::hover());
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(preview.id(), rect, uv, egui::Color32::WHITE);
                ui.painter().rect_stroke(
                    rect,
                    0.0,
                    ui.visuals().widgets.noninteractive.bg_stroke,
                    egui::StrokeKind::Outside,
                );
            }
        }
    });
    if ui.button(t("Print")).clicked() {
        app.print_with_layout(
            state.layout.clone(),
            state.selection,
            state.all_pages,
            state.header.clone(),
            state.footer.clone(),
        );
        return Outcome::Close;
    }
    Outcome::Keep
}
