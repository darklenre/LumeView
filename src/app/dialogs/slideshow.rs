//! The Slideshow dialog: which images, with their own time and text, timing, order, text,
//! transition and music, and exports of the same images as a video, an HTML gallery or contact
//! sheets.

use super::Outcome;
use crate::{
    app::App,
    batch,
    i18n::t,
    platform, sheets,
    slideshow::{self, SlideNote, Transition},
};
use eframe::egui;
use std::{collections::HashMap, path::PathBuf};

/// State of the Slideshow dialog.
pub(crate) struct SlideshowDialog {
    /// Chosen images; empty plays the current folder.
    files: Vec<PathBuf>,
    /// The time and text set for single images.
    notes: HashMap<PathBuf, SlideNote>,
    selected: Option<usize>,
    subfolders: bool,
    resolution: (u32, u32),
    title: String,
    thumb: u32,
}

impl Default for SlideshowDialog {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            notes: HashMap::new(),
            selected: None,
            subfolders: false,
            resolution: (1920, 1080),
            title: t("Gallery"),
            thumb: 240,
        }
    }
}

/// The list of images with the time and text of the selected one.
fn image_list(ui: &mut egui::Ui, state: &mut SlideshowDialog, images: &[PathBuf]) {
    egui::ScrollArea::vertical().id_salt("slideshow-files").max_height(110.0).show(ui, |ui| {
        for (index, path) in images.iter().enumerate() {
            let mut name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some(note) = state.notes.get(path).filter(|n| !n.is_empty()) {
                if let Some(seconds) = note.seconds {
                    name.push_str(&format!("  · {seconds} s"));
                }
                if !note.text.is_empty() {
                    name.push_str(&format!("  · “{}”", note.text));
                }
            }
            if ui.selectable_label(state.selected == Some(index), name).clicked() {
                state.selected = Some(index);
            }
        }
    });
    let Some(path) = state.selected.and_then(|i| images.get(i)).cloned() else {
        ui.small(t("Select an image to give it its own time or text."));
        return;
    };
    let note = state.notes.entry(path.clone()).or_default();
    ui.horizontal(|ui| {
        let mut own = note.seconds.is_some();
        if ui.checkbox(&mut own, t("Own time")).changed() {
            note.seconds = own.then_some(4.0);
        }
        if let Some(seconds) = &mut note.seconds {
            ui.add(egui::DragValue::new(seconds).range(0.5..=600.0).speed(0.1).suffix(" s"));
        }
        ui.label(t("Own text"));
        ui.add(egui::TextEdit::singleline(&mut note.text).desired_width(200.0));
    });
    if state.notes.get(&path).is_some_and(SlideNote::is_empty) {
        state.notes.remove(&path);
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
    egui::ScrollArea::vertical()
        .max_height(ui.ctx().screen_rect().height() * 0.7)
        .show(ui, |ui| contents(app, ui, state))
        .inner
}

fn contents(app: &mut App, ui: &mut egui::Ui, state: &mut SlideshowDialog) -> Outcome {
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
            state.selected = None;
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
        if ui.button(t("Load list")).clicked() {
            if let Some(list) = platform::file_dialog().add_filter("TXT", &["txt"]).pick_file() {
                match std::fs::read_to_string(&list) {
                    Ok(text) => {
                        let (files, notes) = slideshow::read_list(&text, list.parent().unwrap_or(&list));
                        state.files = files;
                        state.notes = notes;
                        state.selected = None;
                    }
                    Err(error) => app.fail(error),
                }
            }
        }
        if ui.add_enabled(count > 0, egui::Button::new(t("Save list"))).clicked() {
            if let Some(list) =
                platform::file_dialog().set_file_name("slideshow.txt").add_filter("TXT", &["txt"]).save_file()
            {
                if let Err(error) =
                    std::fs::write(list, slideshow::write_list(&images(app, state), &state.notes))
                {
                    app.fail(error);
                }
            }
        }
    });
    let list = images(app, state);
    image_list(ui, state, &list);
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
    ui.horizontal(|ui| {
        ui.checkbox(&mut settings.slide_fade, t("Transition between images"));
        ui.add_enabled_ui(settings.slide_fade, |ui| {
            egui::ComboBox::from_id_salt("slide-transition")
                .selected_text(t(settings.slide_transition.name()))
                .show_ui(ui, |ui| {
                    for option in Transition::ALL {
                        ui.selectable_value(&mut settings.slide_transition, option, t(option.name()));
                    }
                });
        });
    });
    ui.horizontal(|ui| {
        ui.label(t("Text on each image"));
        ui.add(
            egui::TextEdit::singleline(&mut settings.slide_text).desired_width(260.0).hint_text("$F · $E"),
        );
    });
    ui.small(t("Placeholders: $F file name, $P folder, $W × $H size, $E date taken, $D today, $T time."));
    ui.horizontal(|ui| {
        ui.label(t("Music"));
        if ui.button(t("Choose")).clicked() {
            if let Some(music) = platform::file_dialog()
                .add_filter(t("Audio"), &["mp3", "ogg", "opus", "flac", "wav", "m4a", "aac"])
                .pick_file()
            {
                settings.slide_music = Some(music);
            }
        }
        if let Some(music) = &settings.slide_music {
            ui.add(egui::Label::new(music.file_name().unwrap_or_default().to_string_lossy()).truncate());
            if ui.small_button("✕").clicked() {
                settings.slide_music = None;
            }
        }
    });
    ui.small(t("While it runs: + and − change the time per image."));
    if ui.add_enabled(count > 0, egui::Button::new(t("Start slideshow"))).clicked() {
        let files = (!state.files.is_empty()).then(|| state.files.clone());
        app.start_slideshow(files, state.notes.clone());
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
            let files = images(app, state);
            let seconds: Vec<f32> = files
                .iter()
                .map(|f| state.notes.get(f).and_then(|n| n.seconds).unwrap_or(app.settings.slide_seconds))
                .collect();
            let (resolution, music) = (state.resolution, app.settings.slide_music.clone());
            app.run_export(move || {
                sheets::slideshow_video(&files, &dest, &seconds, resolution, music.as_deref())
            });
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
