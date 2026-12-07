//! The Edit pages dialog: the pages of the open TIFF or PDF document in a list with small
//! thumbnails, to reorder, turn, remove or insert, then saved over the document or as a new one.

use super::Outcome;
use crate::{
    app::App,
    i18n::t,
    model,
    pages::{NewPage, PageSource},
    platform,
};
use eframe::egui;
use image::RgbaImage;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

/// Side of the thumbnails in the list, in points.
const THUMBNAIL: f32 = 48.0;

/// State of the Edit pages dialog.
pub(crate) struct PageEditor {
    /// The document whose pages are edited.
    pub(crate) path: PathBuf,
    pages: Vec<NewPage>,
    selected: Option<usize>,
    /// Thumbnails of the document's pages that arrived since the last frame, by page number.
    pub(crate) arrived: Vec<(usize, Arc<RgbaImage>)>,
    thumbnails: HashMap<usize, egui::TextureHandle>,
    /// Set when the dialog closes, so that the thumbnails stop loading.
    pub(crate) closed: Arc<AtomicBool>,
}

impl PageEditor {
    pub(crate) fn new(path: PathBuf, count: usize) -> Self {
        Self {
            path,
            pages: (0..count).map(|n| NewPage { source: PageSource::Page(n), turns: 0 }).collect(),
            selected: None,
            arrived: Vec::new(),
            thumbnails: HashMap::new(),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Drop for PageEditor {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
    }
}

/// Shows the page list with its editing buttons; Save replaces the document, Save as writes a
/// new one.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut PageEditor) -> Outcome {
    ui.set_width(460.0);
    for (page, pixels) in state.arrived.drain(..) {
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        );
        let texture = ui.ctx().load_texture(format!("page-{page}"), color, egui::TextureOptions::LINEAR);
        state.thumbnails.insert(page, texture);
    }
    let selected = state.selected.filter(|&i| i < state.pages.len());
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(selected.is_some_and(|i| i > 0), egui::Button::new("▲")).clicked() {
            if let Some(i) = selected {
                state.pages.swap(i, i - 1);
                state.selected = Some(i - 1);
            }
        }
        if ui
            .add_enabled(selected.is_some_and(|i| i + 1 < state.pages.len()), egui::Button::new("▼"))
            .clicked()
        {
            if let Some(i) = selected {
                state.pages.swap(i, i + 1);
                state.selected = Some(i + 1);
            }
        }
        for (label, turn) in [("Turn left", 3), ("Turn right", 1)] {
            if ui.add_enabled(selected.is_some(), egui::Button::new(t(label))).clicked() {
                if let Some(i) = selected {
                    state.pages[i].turns = (state.pages[i].turns + turn) % 4;
                }
            }
        }
        if ui
            .add_enabled(selected.is_some() && state.pages.len() > 1, egui::Button::new(t("Remove")))
            .clicked()
        {
            if let Some(i) = selected {
                state.pages.remove(i);
                state.selected = None;
            }
        }
        if ui.button(t("Insert images")).clicked() {
            if let Some(paths) = platform::file_dialog().pick_files() {
                let at = selected.map_or(state.pages.len(), |i| i + 1);
                let added: Vec<NewPage> = paths
                    .into_iter()
                    .filter(|p| model::supported(p))
                    .map(|p| NewPage { source: PageSource::File(p), turns: 0 })
                    .collect();
                state.pages.splice(at..at, added);
            }
        }
    });
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for (index, page) in state.pages.iter().enumerate() {
            let label = match &page.source {
                PageSource::Page(n) => format!("{} {}", t("Page"), n + 1),
                PageSource::File(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            };
            let label = match page.turns {
                0 => format!("{}. {label}", index + 1),
                turns => format!("{}. {label}  ({}°)", index + 1, u32::from(turns) * 90),
            };
            let response = ui
                .horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(THUMBNAIL), egui::Sense::hover());
                    let texture = match page.source {
                        PageSource::Page(n) => state.thumbnails.get(&n),
                        PageSource::File(_) => None,
                    };
                    match texture {
                        Some(texture) => {
                            let size = texture.size_vec2();
                            let turned = page.turns % 2 == 1;
                            let (w, h) = if turned { (size.y, size.x) } else { (size.x, size.y) };
                            let fit = (THUMBNAIL / w).min(THUMBNAIL / h);
                            let shown = egui::Rect::from_center_size(rect.center(), size * fit);
                            egui::Image::new((texture.id(), size * fit))
                                .rotate(
                                    f32::from(page.turns) * std::f32::consts::FRAC_PI_2,
                                    egui::Vec2::splat(0.5),
                                )
                                .paint_at(ui, shown);
                        }
                        None => {
                            ui.painter().rect_filled(rect.shrink(6.0), 2.0, ui.visuals().faint_bg_color);
                        }
                    }
                    ui.selectable_label(state.selected == Some(index), label)
                })
                .inner;
            if response.clicked() {
                state.selected = Some(index);
            }
        }
    });
    if app.edits.dirty {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            t("Unsaved changes to the shown page are not included."),
        );
    }
    if crate::backend::is_vector(&state.path) {
        ui.small(t("PDF pages are saved as images at 150 DPI."));
    }
    let mut outcome = Outcome::Keep;
    ui.horizontal(|ui| {
        if ui.add_enabled(!app.background.busy, egui::Button::new(t("Save"))).clicked() {
            app.save_pages(state.pages.clone(), state.path.clone());
            outcome = Outcome::Close;
        }
        if ui.add_enabled(!app.background.busy, egui::Button::new(t("Save as"))).clicked() {
            let name = state.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let mut dialog = platform::file_dialog()
                .set_file_name(name)
                .add_filter(t("TIFF or PDF document"), &["tif", "tiff", "pdf"]);
            if let Some(parent) = state.path.parent() {
                dialog = dialog.set_directory(parent);
            }
            if let Some(dest) = dialog.save_file() {
                app.save_pages(state.pages.clone(), dest);
                outcome = Outcome::Close;
            }
        }
    });
    outcome
}
