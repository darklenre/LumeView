//! The Slideshow dialog: which images, timing, order, text and fade, and exports of the same
//! images as a video, an HTML gallery or contact sheets.

use super::Outcome;
use crate::{app::App, batch, i18n::t, platform, sheets};
use eframe::egui;
use std::path::PathBuf;

/// State of the Slideshow dialog.
pub(crate) struct SlideshowDialog {
    /// Chosen images; empty plays the current folder.
    files: Vec<PathBuf>,
    subfolders: bool,
    resolution: (u32, u32),
    title: String,
    thumb: u32,
}

impl Default for SlideshowDialog {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            subfolders: false,
            resolution: (1920, 1080),
            title: t("Gallery"),
            thumb: 240,
        }
    }
}

/// The images the slideshow and exports use.
fn images(app: &App, state: &SlideshowDialog) -> Vec<PathBuf> {
    if state.files.is_empty() {
        app.document.files.clone()
    } else {
        state.files.clone()
    }
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut SlideshowDialog) -> Outcome {
    ui.set_width(520.0);
    let count = images(app, state).len();
    ui.label(if state.files.is_empty() {
        format!("{} · {count}", t("Images of the current folder"))
    } else {
        format!("{} · {count}", t("Chosen images"))
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(t("Add images")).clicked() {
            if let Some(files) = platform::file_dialog().pick_files() {
                state.files.extend(files);
            }
        }
        if ui.button(t("Add a folder")).clicked() {
            if let Some(folder) = platform::file_dialog().pick_folder() {
                state.files.extend(batch::images_in(&folder, state.subfolders));
            }
        }
        ui.checkbox(&mut state.subfolders, t("With subfolders"));
        if !state.files.is_empty() && ui.button(t("Use the current folder")).clicked() {
            state.files.clear();
        }
    });
    ui.separator();
    let settings = &mut app.settings;
    ui.add(
        egui::Slider::new(&mut settings.slide_seconds, 0.5..=60.0)
            .step_by(0.5)
            .suffix(" s")
            .text(t("Time per image")),
    );
    ui.checkbox(&mut settings.slide_random, t("Random order"));
    ui.checkbox(&mut settings.slide_stop_at_end, t("Stop after the last image"));
    ui.checkbox(&mut settings.slide_fade, t("Fade between images"));
    ui.horizontal(|ui| {
        ui.label(t("Text on each image"));
        ui.add(
            egui::TextEdit::singleline(&mut settings.slide_text).desired_width(260.0).hint_text("$F · $E"),
        );
    });
    ui.small(t("Placeholders: $F file name, $P folder, $W × $H size, $E date taken, $D today, $T time."));
    ui.small(t("While it runs: + and − change the time per image."));
    if ui.add_enabled(count > 0, egui::Button::new(t("Start slideshow"))).clicked() {
        let files = (!state.files.is_empty()).then(|| state.files.clone());
        app.start_slideshow(files);
        return Outcome::Close;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(t("Video"));
        for (label, size) in
            [("1280 × 720", (1280, 720)), ("1920 × 1080", (1920, 1080)), ("3840 × 2160", (3840, 2160))]
        {
            ui.radio_value(&mut state.resolution, size, label);
        }
    });
    if ui.add_enabled(count > 0, egui::Button::new(t("Save as video (MP4)"))).clicked() {
        if let Some(dest) =
            platform::file_dialog().set_file_name("slideshow.mp4").add_filter("MP4", &["mp4"]).save_file()
        {
            let (files, seconds, resolution) =
                (images(app, state), app.settings.slide_seconds, state.resolution);
            app.run_export(move || sheets::slideshow_video(&files, &dest, seconds, resolution));
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(t("Gallery title"));
        ui.add(egui::TextEdit::singleline(&mut state.title).desired_width(200.0));
        ui.add(egui::DragValue::new(&mut state.thumb).range(80..=800).suffix(" px"));
    });
    if ui.add_enabled(count > 0, egui::Button::new(t("Save as HTML gallery"))).clicked() {
        if let Some(folder) = platform::file_dialog().pick_folder() {
            let (files, title, thumb) = (images(app, state), state.title.clone(), state.thumb);
            app.run_export(move || sheets::html_gallery(&files, &folder, &title, thumb));
        }
    }
    if ui.add_enabled(count > 0, egui::Button::new(t("Contact sheet"))).clicked() {
        app.feedback.dialog = Some(super::Dialog::ContactSheet(super::ContactSheet::new(images(app, state))));
        return Outcome::Close;
    }
    Outcome::Keep
}
