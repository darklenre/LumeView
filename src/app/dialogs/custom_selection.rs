//! The Create custom selection dialog (Shift+C): position and size typed in pixels, centimetres
//! or inches, an optional aspect ratio and standard paper and screen sizes.

use super::Outcome;
use crate::{app::App, i18n::t, model::Crop};
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    Pixels,
    Centimeters,
    Inches,
}

impl Unit {
    fn name(self) -> String {
        match self {
            Unit::Pixels => t("pixels"),
            Unit::Centimeters => t("cm"),
            Unit::Inches => t("inches"),
        }
    }
    /// Pixels per unit at `dpi`.
    fn pixels(self, dpi: f64) -> f64 {
        match self {
            Unit::Pixels => 1.0,
            Unit::Centimeters => dpi / 2.54,
            Unit::Inches => dpi,
        }
    }
}

/// Aspect ratios offered by the dialog; `None` leaves the size free.
const RATIOS: [(&str, Option<f64>); 13] = [
    ("Free", None),
    ("1:1", Some(1.0)),
    ("3:2", Some(1.5)),
    ("2:3", Some(2.0 / 3.0)),
    ("4:3", Some(4.0 / 3.0)),
    ("3:4", Some(0.75)),
    ("5:4", Some(1.25)),
    ("4:5", Some(0.8)),
    ("16:9", Some(16.0 / 9.0)),
    ("9:16", Some(9.0 / 16.0)),
    ("16:10", Some(1.6)),
    ("21:9", Some(21.0 / 9.0)),
    ("√2 (A4)", Some(std::f64::consts::SQRT_2)),
];

/// Standard sizes: label, width, height and unit.
const SIZES: [(&str, f64, f64, Unit); 10] = [
    ("9 × 13 cm", 9.0, 13.0, Unit::Centimeters),
    ("10 × 15 cm", 10.0, 15.0, Unit::Centimeters),
    ("13 × 18 cm", 13.0, 18.0, Unit::Centimeters),
    ("20 × 30 cm", 20.0, 30.0, Unit::Centimeters),
    ("A5 (14.8 × 21 cm)", 14.8, 21.0, Unit::Centimeters),
    ("A4 (21 × 29.7 cm)", 21.0, 29.7, Unit::Centimeters),
    ("Letter (8.5 × 11 in)", 8.5, 11.0, Unit::Inches),
    ("1280 × 720", 1280.0, 720.0, Unit::Pixels),
    ("1920 × 1080", 1920.0, 1080.0, Unit::Pixels),
    ("3840 × 2160", 3840.0, 2160.0, Unit::Pixels),
];

/// State of the Create custom selection dialog.
pub(crate) struct CustomSelection {
    x: String,
    y: String,
    width: String,
    height: String,
    unit: Unit,
    dpi: String,
    ratio: usize,
}

impl CustomSelection {
    pub(crate) fn new(crop: Crop) -> Self {
        Self {
            x: crop.x.to_string(),
            y: crop.y.to_string(),
            width: crop.w.to_string(),
            height: crop.h.to_string(),
            unit: Unit::Pixels,
            dpi: "300".into(),
            ratio: 0,
        }
    }
    fn dpi(&self) -> f64 {
        number(&self.dpi).filter(|dpi| *dpi > 0.0).unwrap_or(300.0)
    }
    /// The typed rectangle in pixels, when every field holds a number.
    fn crop(&self) -> Option<Crop> {
        let scale = self.unit.pixels(self.dpi());
        let pixels = |s: &str| number(s).filter(|v| *v >= 0.0).map(|v| (v * scale).round() as u32);
        let crop = Crop {
            x: pixels(&self.x)?,
            y: pixels(&self.y)?,
            w: pixels(&self.width)?,
            h: pixels(&self.height)?,
        };
        (crop.w > 0 && crop.h > 0).then_some(crop)
    }
    /// Writes `value` pixels into `field` in the current unit.
    fn set(&self, field: &mut String, value: f64) {
        let v = value / self.unit.pixels(self.dpi());
        *field = if self.unit == Unit::Pixels { format!("{}", v.round()) } else { format!("{v:.2}") };
    }
    /// Converts every field to `unit`.
    fn change_unit(&mut self, unit: Unit) {
        if let Some(crop) = self.crop() {
            self.unit = unit;
            let (mut x, mut y, mut w, mut h) = Default::default();
            self.set(&mut x, f64::from(crop.x));
            self.set(&mut y, f64::from(crop.y));
            self.set(&mut w, f64::from(crop.w));
            self.set(&mut h, f64::from(crop.h));
            (self.x, self.y, self.width, self.height) = (x, y, w, h);
        } else {
            self.unit = unit;
        }
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Shows the dialog; Apply selects the typed rectangle, kept inside the image.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut CustomSelection) -> Outcome {
    let (image_width, image_height) = app.dimensions();
    let mut width_changed = false;
    egui::Grid::new("custom-selection").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(t("Left (X)"));
        ui.add(egui::TextEdit::singleline(&mut state.x).desired_width(80.0));
        ui.label(t("Top (Y)"));
        ui.add(egui::TextEdit::singleline(&mut state.y).desired_width(80.0));
        ui.end_row();
        ui.label(t("Width"));
        width_changed = ui.add(egui::TextEdit::singleline(&mut state.width).desired_width(80.0)).changed();
        ui.label(t("Height"));
        let height_changed =
            ui.add(egui::TextEdit::singleline(&mut state.height).desired_width(80.0)).changed();
        ui.end_row();
        if let Some(ratio) = RATIOS[state.ratio].1 {
            if width_changed {
                if let Some(w) = number(&state.width) {
                    state.height = trim(w / ratio, state.unit);
                }
            } else if height_changed {
                if let Some(h) = number(&state.height) {
                    state.width = trim(h * ratio, state.unit);
                }
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(t("Unit"));
        for unit in [Unit::Pixels, Unit::Centimeters, Unit::Inches] {
            if ui.radio(state.unit == unit, unit.name()).clicked() && state.unit != unit {
                state.change_unit(unit);
            }
        }
        ui.add_enabled_ui(state.unit != Unit::Pixels, |ui| {
            ui.label("DPI");
            ui.add(egui::TextEdit::singleline(&mut state.dpi).desired_width(50.0));
        });
    });
    ui.horizontal(|ui| {
        ui.label(t("Aspect ratio"));
        egui::ComboBox::from_id_salt("custom-selection-ratio")
            .selected_text(t(RATIOS[state.ratio].0))
            .show_ui(ui, |ui| {
                for (index, (label, _)) in RATIOS.iter().enumerate() {
                    if ui.selectable_value(&mut state.ratio, index, t(label)).changed() {
                        if let (Some(ratio), Some(w)) = (RATIOS[index].1, number(&state.width)) {
                            state.height = trim(w / ratio, state.unit);
                        }
                    }
                }
            });
        ui.label(t("Standard size"));
        egui::ComboBox::from_id_salt("custom-selection-size").selected_text("—").show_ui(ui, |ui| {
            for (label, w, h, unit) in SIZES {
                if ui.selectable_label(false, t(label)).clicked() {
                    state.change_unit(unit);
                    state.width = trim(w, unit);
                    state.height = trim(h, unit);
                    state.ratio = 0;
                }
            }
        });
    });
    ui.add_space(4.0);
    let crop = state.crop();
    ui.horizontal(|ui| {
        if ui.add_enabled(crop.is_some(), egui::Button::new(t("Center in the image"))).clicked() {
            if let Some(c) = crop {
                let x = f64::from(image_width.saturating_sub(c.w) / 2);
                let y = f64::from(image_height.saturating_sub(c.h) / 2);
                let (mut sx, mut sy) = (String::new(), String::new());
                state.set(&mut sx, x);
                state.set(&mut sy, y);
                (state.x, state.y) = (sx, sy);
            }
        }
        if let Some(c) = crop {
            ui.label(format!("{} × {} px", c.w, c.h));
        }
    });
    if ui.add_enabled(crop.is_some(), egui::Button::new(t("Select"))).clicked() {
        if let Some(crop) = crop {
            app.edits.lossless = false;
            app.edits.ratio = RATIOS[state.ratio].1.map(|r| r as f32);
            app.edits.selection = Some(crop.bounded(image_width, image_height));
            app.align_selection();
            return Outcome::Close;
        }
    }
    Outcome::Keep
}

/// `value` written for a field in `unit`: whole pixels, or two decimals.
fn trim(value: f64, unit: Unit) -> String {
    if unit == Unit::Pixels {
        format!("{}", value.round().max(1.0))
    } else {
        format!("{value:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_convert_through_the_dpi() {
        let mut state = CustomSelection::new(Crop { x: 0, y: 0, w: 300, h: 600 });
        state.change_unit(Unit::Inches);
        assert_eq!((state.width.as_str(), state.height.as_str()), ("1.00", "2.00"));
        state.change_unit(Unit::Centimeters);
        assert_eq!(state.width, "2.54");
        state.width = "10".into();
        state.height = "15".into();
        assert_eq!(state.crop(), Some(Crop { x: 0, y: 0, w: 1181, h: 1772 }));
        state.change_unit(Unit::Pixels);
        assert_eq!(state.width, "1181");
    }

    #[test]
    fn empty_or_invalid_fields_select_nothing() {
        let mut state = CustomSelection::new(Crop { x: 1, y: 2, w: 3, h: 4 });
        state.width = "abc".into();
        assert_eq!(state.crop(), None);
        state.width = "0".into();
        assert_eq!(state.crop(), None);
    }
}
