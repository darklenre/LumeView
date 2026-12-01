//! The resize dialog (Ctrl+R): size in pixels, percent, centimetres or inches, presets, the
//! resampling filter and optional sharpening afterwards.

use super::Outcome;
use crate::{app::App, error::Error, filters, i18n::t};
use eframe::egui;
use image::imageops::FilterType;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    Pixels,
    Percent,
    Centimeters,
    Inches,
}

const FILTERS: [(&str, FilterType); 5] = [
    ("Lanczos (sharpest)", FilterType::Lanczos3),
    ("Bicubic", FilterType::CatmullRom),
    ("Bilinear", FilterType::Triangle),
    ("Gaussian (softest)", FilterType::Gaussian),
    ("Nearest neighbour (pixel art)", FilterType::Nearest),
];

/// State of the resize dialog.
pub(crate) struct Resize {
    original: (u32, u32),
    width: String,
    height: String,
    /// Keep the aspect ratio while typing.
    locked: bool,
    unit: Unit,
    dpi: String,
    filter: usize,
    sharpen: bool,
}

impl Resize {
    pub(crate) fn new(original: (u32, u32)) -> Self {
        Self {
            original,
            width: original.0.to_string(),
            height: original.1.to_string(),
            locked: true,
            unit: Unit::Pixels,
            dpi: "300".into(),
            filter: 0,
            sharpen: false,
        }
    }
    fn dpi(&self) -> f64 {
        number(&self.dpi).filter(|d| *d > 0.0).unwrap_or(300.0)
    }
    /// Pixels per unit along each axis.
    fn scale(&self) -> (f64, f64) {
        match self.unit {
            Unit::Pixels => (1.0, 1.0),
            Unit::Percent => (f64::from(self.original.0) / 100.0, f64::from(self.original.1) / 100.0),
            Unit::Centimeters => (self.dpi() / 2.54, self.dpi() / 2.54),
            Unit::Inches => (self.dpi(), self.dpi()),
        }
    }
    /// The typed size in pixels, when valid.
    fn pixels(&self) -> Option<(u32, u32)> {
        let (sx, sy) = self.scale();
        let w = (number(&self.width)? * sx).round();
        let h = (number(&self.height)? * sy).round();
        let valid = |v: f64| (1.0..=30_000.0).contains(&v);
        (valid(w) && valid(h) && w * h <= 100_000_000.0).then_some((w as u32, h as u32))
    }
    /// Writes a size in pixels into the fields, in the current unit.
    fn set_pixels(&mut self, (w, h): (u32, u32)) {
        let (sx, sy) = self.scale();
        let text =
            |v: f64| if self.unit == Unit::Pixels { format!("{}", v.round()) } else { format!("{v:.2}") };
        (self.width, self.height) = (text(f64::from(w) / sx), text(f64::from(h) / sy));
    }
    fn change_unit(&mut self, unit: Unit) {
        let pixels = self.pixels();
        self.unit = unit;
        if let Some(pixels) = pixels {
            self.set_pixels(pixels);
        }
    }
    /// The largest size with the original aspect ratio that fits in `bounds`.
    fn fit(&self, bounds: (u32, u32)) -> (u32, u32) {
        let (w, h) = (f64::from(self.original.0), f64::from(self.original.1));
        let scale = (f64::from(bounds.0) / w).min(f64::from(bounds.1) / h);
        (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1))
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Resizes the image to the typed dimensions in the background.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Resize) -> Outcome {
    let (ow, oh) = (f64::from(state.original.0), f64::from(state.original.1));
    ui.label(format!("{} · {} × {} px", t("Current size"), state.original.0, state.original.1));
    let mut width_changed = false;
    let mut height_changed = false;
    ui.horizontal(|ui| {
        ui.label(t("Width"));
        width_changed = ui.add(egui::TextEdit::singleline(&mut state.width).desired_width(80.0)).changed();
        ui.label(t("Height"));
        height_changed = ui.add(egui::TextEdit::singleline(&mut state.height).desired_width(80.0)).changed();
        if ui.button(t("Swap width and height")).clicked() {
            std::mem::swap(&mut state.width, &mut state.height);
            state.locked = false;
        }
    });
    ui.horizontal(|ui| {
        for (unit, label) in [
            (Unit::Pixels, t("pixels")),
            (Unit::Percent, "%".into()),
            (Unit::Centimeters, "cm".into()),
            (Unit::Inches, t("inches")),
        ] {
            if ui.radio(state.unit == unit, label).clicked() && state.unit != unit {
                state.change_unit(unit);
            }
        }
        ui.add_enabled_ui(matches!(state.unit, Unit::Centimeters | Unit::Inches), |ui| {
            ui.label("DPI");
            ui.add(egui::TextEdit::singleline(&mut state.dpi).desired_width(50.0));
        });
    });
    ui.checkbox(&mut state.locked, t("Keep aspect ratio"));
    if state.locked {
        let (sx, sy) = state.scale();
        if width_changed {
            if let Some(w) = number(&state.width) {
                let h = w * sx * oh / ow / sy;
                state.height = if state.unit == Unit::Pixels {
                    format!("{}", h.round().max(1.0))
                } else {
                    format!("{h:.2}")
                };
            }
        } else if height_changed {
            if let Some(h) = number(&state.height) {
                let w = h * sy * ow / oh / sx;
                state.width = if state.unit == Unit::Pixels {
                    format!("{}", w.round().max(1.0))
                } else {
                    format!("{w:.2}")
                };
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Presets"));
        let screen = ui.ctx().input(|i| i.viewport().monitor_size).map(|s| {
            let ppp = ui.ctx().pixels_per_point();
            ((s.x * ppp) as u32, (s.y * ppp) as u32)
        });
        let half = ((state.original.0 / 2).max(1), (state.original.1 / 2).max(1));
        let double = (state.original.0.saturating_mul(2), state.original.1.saturating_mul(2));
        let mut presets = vec![
            ("50%".to_owned(), half),
            ("200%".to_owned(), double),
            ("1280 × 720".to_owned(), state.fit((1280, 720))),
            ("1920 × 1080".to_owned(), state.fit((1920, 1080))),
            ("3840 × 2160".to_owned(), state.fit((3840, 2160))),
        ];
        if let Some(screen) = screen {
            presets.push((t("Fit the screen"), state.fit(screen)));
        }
        for (label, size) in presets {
            if ui.small_button(label).clicked() {
                state.locked = true;
                state.set_pixels(size);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Resampling"));
        egui::ComboBox::from_id_salt("resize-filter").selected_text(t(FILTERS[state.filter].0)).show_ui(
            ui,
            |ui| {
                for (index, (label, _)) in FILTERS.iter().enumerate() {
                    ui.selectable_value(&mut state.filter, index, t(label));
                }
            },
        );
    });
    ui.checkbox(&mut state.sharpen, t("Sharpen after resampling"));
    let dimensions = state.pixels();
    match dimensions {
        Some((w, h)) => {
            ui.small(format!("{w} × {h} px · {:.1} MP", f64::from(w) * f64::from(h) / 1e6));
        }
        None => {
            ui.small(t("Use dimensions from 1 to 30,000 px and up to 100 megapixels."));
        }
    }
    if ui.add_enabled(dimensions.is_some(), egui::Button::new(t("Apply"))).clicked() {
        if let Some((w, h)) = dimensions {
            if u64::from(w) * u64::from(h) > 100_000_000 {
                app.fail(Error::Message("Limit in this version: 100 megapixels."));
                return Outcome::Keep;
            }
            let (filter, sharpen) = (FILTERS[state.filter].1, state.sharpen);
            app.start_pixel_edit(move |image| {
                let resized = image::imageops::resize(image, w, h, filter);
                Ok(if sharpen { filters::sharpen(&resized, 20) } else { resized })
            });
            return Outcome::Close;
        }
    }
    Outcome::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_presets_convert_to_pixels() {
        let mut state = Resize::new((4000, 3000));
        state.change_unit(Unit::Percent);
        assert_eq!((state.width.as_str(), state.height.as_str()), ("100.00", "100.00"));
        state.width = "50".into();
        state.height = "25".into();
        assert_eq!(state.pixels(), Some((2000, 750)));
        state.change_unit(Unit::Inches);
        assert_eq!(state.width, "6.67");
        state.change_unit(Unit::Pixels);
        assert_eq!(state.pixels(), Some((2001, 750)));
        assert_eq!(state.fit((1920, 1080)), (1440, 1080));
        state.width = "40000".into();
        assert_eq!(state.pixels(), None);
    }
}
