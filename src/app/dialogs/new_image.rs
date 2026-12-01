//! The New image dialog (Shift+N): an empty image of a chosen size and background.

use super::{Outcome, PendingAction};
use crate::{app::App, i18n::t};
use eframe::egui;

/// State of the New image dialog.
pub(crate) struct NewImage {
    pub(crate) width: String,
    pub(crate) height: String,
    pub(crate) color: [u8; 3],
    pub(crate) transparent: bool,
}

impl NewImage {
    pub(crate) fn new(size: (u32, u32)) -> Self {
        Self { width: size.0.to_string(), height: size.1.to_string(), color: [255; 3], transparent: false }
    }
    fn size(&self) -> Option<(u32, u32)> {
        let parse = |s: &str| s.trim().parse::<u32>().ok().filter(|n| (1..=30_000).contains(n));
        let (w, h) = (parse(&self.width)?, parse(&self.height)?);
        (u64::from(w) * u64::from(h) <= 100_000_000).then_some((w, h))
    }
}

/// Creates the image on Apply; unsaved changes of the current image are confirmed first.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut NewImage) -> Outcome {
    ui.horizontal(|ui| {
        ui.label(t("Width"));
        ui.add(egui::TextEdit::singleline(&mut state.width).desired_width(80.0));
        ui.label(t("Height"));
        ui.add(egui::TextEdit::singleline(&mut state.height).desired_width(80.0));
        ui.label("px");
    });
    ui.horizontal(|ui| {
        for (label, w, h) in [
            ("1280 × 720", 1280, 720),
            ("1920 × 1080", 1920, 1080),
            ("1080 × 1080", 1080, 1080),
            ("3840 × 2160", 3840, 2160),
        ] {
            if ui.small_button(label).clicked() {
                (state.width, state.height) = (w.to_string(), h.to_string());
            }
        }
    });
    ui.checkbox(&mut state.transparent, t("Transparent background"));
    if !state.transparent {
        ui.horizontal(|ui| {
            ui.label(t("Background color"));
            ui.color_edit_button_srgb(&mut state.color);
        });
    }
    let size = state.size();
    if size.is_none() {
        ui.small(t("Use dimensions from 1 to 30,000 px and up to 100 megapixels."));
    }
    if ui.add_enabled(size.is_some(), egui::Button::new(t("Create"))).clicked() {
        if let Some((w, h)) = size {
            let [r, g, b] = state.color;
            let color = if state.transparent { [0; 4] } else { [r, g, b, 255] };
            let ctx = ui.ctx().clone();
            if !app.confirm_abandon(PendingAction::NewImage(w, h, color)) {
                app.new_image(&ctx, w, h, color);
            }
            return Outcome::Close;
        }
    }
    Outcome::Keep
}
