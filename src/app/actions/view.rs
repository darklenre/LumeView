//! View state: dimensions, display rotation, fullscreen, zoom and fit modes.

use crate::{
    app::App,
    i18n::t,
    model::{self, Fit},
    view_rotation,
};
use eframe::egui::{self, Pos2, Vec2};
use std::time::Instant;

/// Fit modes with their menu labels, in the order of the 1–7 shortcuts.
pub(crate) const FITS: [(&str, Fit); 7] = [
    ("1  Tamanho original (1:1)", Fit::Original),
    ("2  Ajustar apenas imagens grandes", Fit::Large),
    ("3  Ajustar todas à janela", Fit::All),
    ("4  Esticar à janela", Fit::Stretch),
    ("5  Ajustar largura", Fit::Width),
    ("6  Ajustar altura", Fit::Height),
    ("7  Ajustar lado menor", Fit::SmallSide),
];

impl App {
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        self.document.image.as_ref().map(|i| i.dimensions()).unwrap_or((1, 1))
    }
    pub(crate) fn view_dimensions(&self) -> (u32, u32) {
        self.view.rotation.dimensions(self.dimensions())
    }
    pub(crate) fn rotate_view(&mut self, clockwise: Option<bool>) {
        if let Some(clockwise) = clockwise {
            self.view.rotation.turn(clockwise);
        } else {
            self.view.rotation = view_rotation::Rotation::default();
        }
        self.view.pan = Vec2::ZERO;
        self.view.align = true;
        self.edits.drag_start = None;
    }
    pub(crate) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.chrome.fullscreen = !self.chrome.fullscreen;
        if self.chrome.fullscreen {
            self.edits.selection = None;
            self.edits.drag_start = None;
            self.edits.lossless = false;
        }
        if self.view.fit == Fit::Width || self.settings.zoom_top_left {
            self.view.align = true;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.chrome.fullscreen));
        if !self.chrome.fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.settings.show_title_bar));
        }
    }
    pub(crate) fn zoom_by(&mut self, f: f32) {
        let (w, h) = self.view_dimensions();
        let s = model::display_scale(
            self.view.fit,
            (w, h),
            (self.view.canvas.width(), self.view.canvas.height()),
            self.view.zoom,
            self.view.pixel_ratio,
        )
        .0;
        self.view.zoom = (s * self.view.pixel_ratio * f).clamp(0.01, 64.0);
        if self.view.fit != Fit::Custom {
            self.view.wheel_fit = self.view.fit;
        }
        self.view.fit = Fit::Custom;
        if self.settings.zoom_top_left {
            self.view.align = true;
        }
        self.show_zoom_notice();
    }
    pub(crate) fn zoom_at_pointer(&mut self, factor: f32, pointer: Pos2) {
        let old = self.view.shown;
        if old.width() <= 0.0 || old.height() <= 0.0 {
            return;
        }
        self.zoom_by(factor);
        let (w, h) = self.view_dimensions();
        let (sx, sy) = model::display_scale(
            self.view.fit,
            (w, h),
            (self.view.canvas.width(), self.view.canvas.height()),
            self.view.zoom,
            self.view.pixel_ratio,
        );
        let (x, y) = model::anchored_zoom_pan(
            (pointer.x, pointer.y),
            (old.left(), old.top()),
            (old.width(), old.height()),
            (w as f32 * sx, h as f32 * sy),
            (self.view.canvas.center().x, self.view.canvas.center().y),
            (self.view.canvas.width(), self.view.canvas.height()),
        );
        self.view.pan = Vec2::new(x, y);
        self.view.align = false;
    }
    pub(crate) fn toggle_zoom_alignment(&mut self) {
        self.settings.zoom_top_left = !self.settings.zoom_top_left;
        self.view.pan = Vec2::ZERO;
        self.view.align = true;
        let label =
            if self.settings.zoom_top_left { "Zoom: canto superior esquerdo" } else { "Zoom: centro" };
        self.view.zoom_notice = Some((t(label), Instant::now()));
    }
    pub(crate) fn set_fit(&mut self, fit: Fit) {
        self.view.fit = fit;
        if fit != Fit::Custom {
            self.view.wheel_fit = fit;
        }
        self.view.pan = Vec2::ZERO;
        self.view.align = true;
        self.show_zoom_notice();
    }
    fn show_zoom_notice(&mut self) {
        let label = FITS
            .iter()
            .find(|(_, fit)| *fit == self.view.fit)
            .map(|(label, _)| label.to_string())
            .unwrap_or_else(|| format!("Zoom manual · {:.0}%", self.view.zoom * 100.0));
        self.view.zoom_notice = Some((label, Instant::now()));
    }
}
