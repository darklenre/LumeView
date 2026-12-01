//! Image effects: colour adjustments, channel operations and neighbourhood filters, the Effects
//! dialog that previews them, and their application to the whole image or to a selection.

use crate::{
    colors, filters,
    i18n::t,
    model::Crop,
    selection::{self, Area},
};
use eframe::egui;
use image::RgbaImage;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Red,
    Green,
    Blue,
    Alpha,
}

impl Channel {
    const COLORS: [Channel; 3] = [Channel::Red, Channel::Green, Channel::Blue];
    fn index(self) -> usize {
        self as usize
    }
    fn name(self) -> String {
        match self {
            Channel::Red => t("Red"),
            Channel::Green => t("Green"),
            Channel::Blue => t("Blue"),
            Channel::Alpha => t("Alpha (transparency)"),
        }
    }
}

/// The eye colour that red-eye reduction removes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EyeColor {
    Red,
    Green,
    Yellow,
}

/// The channel orders that Swap colors offers, as indices into RGB.
pub const SWAPS: [([usize; 3], &str); 5] = [
    ([0, 2, 1], "RGB → RBG"),
    ([2, 1, 0], "RGB → BGR"),
    ([2, 0, 1], "RGB → BRG"),
    ([1, 0, 2], "RGB → GRB"),
    ([1, 2, 0], "RGB → GBR"),
];

/// Brightness, contrast, gamma, saturation and colour balance in one pass.
#[derive(Clone, Copy, PartialEq)]
pub struct Corrections {
    pub brightness: f32,
    pub contrast: f32,
    pub gamma: f32,
    pub saturation: f32,
    /// Red, green and blue balance, −100 to 100.
    pub balance: [f32; 3],
}

impl Default for Corrections {
    fn default() -> Self {
        Self { brightness: 0.0, contrast: 0.0, gamma: 1.0, saturation: 100.0, balance: [0.0; 3] }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Effect {
    Grayscale,
    Sepia,
    Negative,
    InvertChannel(Channel),
    SwapChannels([usize; 3]),
    ShowChannel(Channel),
    AutoLevels,
    Corrections(Corrections),
    BrightnessContrast {
        brightness: f32,
        contrast: f32,
    },
    Saturation(f32),
    Temperature(f32),
    Posterize(u8),
    ReduceColors {
        colors: u16,
        dither: bool,
    },
    ReplaceColor {
        from: [u8; 3],
        to: [u8; 3],
        tolerance: u8,
    },
    /// Pixels close to `color` (when `by_color`) become transparent; the opacity of the others
    /// is multiplied by `opacity` percent.
    Transparency {
        by_color: bool,
        color: [u8; 3],
        tolerance: u8,
        opacity: f32,
    },
    RedEye(EyeColor),
    /// A colour laid over the pixels at `opacity` percent, to highlight an area.
    ColorOverlay {
        color: [u8; 3],
        opacity: f32,
    },
    Sharpen(u8),
    Blur(f32),
    Median(u8),
    Emboss,
    Edges,
    OilPaint(u8),
    Explosion(u8),
    Pixelize(u32),
    Button3d(u32),
    StainedGlass(u32),
    TiltShift {
        focus: filters::Focus,
        blur: f32,
        saturation: f32,
    },
}

/// Every effect with its default settings, in the order of the Effects dialog.
pub fn catalog() -> Vec<Effect> {
    vec![
        Effect::Corrections(Corrections::default()),
        Effect::BrightnessContrast { brightness: 0.0, contrast: 0.0 },
        Effect::Saturation(100.0),
        Effect::Temperature(0.0),
        Effect::AutoLevels,
        Effect::Grayscale,
        Effect::Sepia,
        Effect::Negative,
        Effect::InvertChannel(Channel::Red),
        Effect::SwapChannels(SWAPS[0].0),
        Effect::ShowChannel(Channel::Red),
        Effect::Posterize(4),
        Effect::ReduceColors { colors: 256, dither: true },
        Effect::ReplaceColor { from: [255, 255, 255], to: [0, 0, 0], tolerance: 10 },
        Effect::Transparency { by_color: true, color: [255, 255, 255], tolerance: 10, opacity: 100.0 },
        Effect::RedEye(EyeColor::Red),
        Effect::ColorOverlay { color: [255, 230, 0], opacity: 40.0 },
        Effect::Sharpen(30),
        Effect::Blur(2.0),
        Effect::Median(1),
        Effect::Emboss,
        Effect::Edges,
        Effect::OilPaint(3),
        Effect::Explosion(5),
        Effect::Pixelize(10),
        Effect::Button3d(10),
        Effect::StainedGlass(24),
        Effect::TiltShift {
            focus: filters::Focus { center: 0.55, size: 0.2, circle: false },
            blur: 6.0,
            saturation: 130.0,
        },
    ]
}

/// The position in `catalog` of the entry of the same kind as `effect`.
pub fn position(catalog: &[Effect], effect: Effect) -> usize {
    let kind = std::mem::discriminant(&effect);
    catalog.iter().position(|e| std::mem::discriminant(e) == kind).unwrap_or(0)
}

impl Effect {
    pub fn name(&self) -> String {
        match self {
            Effect::Grayscale => t("Black and white"),
            Effect::Sepia => t("Sepia"),
            Effect::Negative => t("Negative"),
            Effect::InvertChannel(_) => t("Negative of one channel"),
            Effect::SwapChannels(_) => t("Swap colors"),
            Effect::ShowChannel(_) => t("Show channel"),
            Effect::AutoLevels => t("Auto-adjust colors"),
            Effect::Corrections(_) => t("Color corrections"),
            Effect::BrightnessContrast { .. } => t("Brightness and contrast"),
            Effect::Saturation(_) => t("Saturation"),
            Effect::Temperature(_) => t("Warm or cool tones"),
            Effect::Posterize(_) => t("Posterize"),
            Effect::ReduceColors { .. } => t("Reduce colors"),
            Effect::ReplaceColor { .. } => t("Replace color"),
            Effect::Transparency { .. } => t("Transparency"),
            Effect::RedEye(_) => t("Red-eye reduction"),
            Effect::ColorOverlay { .. } => t("Highlight with a color"),
            Effect::Sharpen(_) => t("Sharpen"),
            Effect::Blur(_) => t("Blur"),
            Effect::Median(_) => t("Median filter (noise reduction)"),
            Effect::Emboss => t("Emboss"),
            Effect::Edges => t("Edge detection"),
            Effect::OilPaint(_) => t("Oil paint"),
            Effect::Explosion(_) => t("Explosion"),
            Effect::Pixelize(_) => t("Pixelize"),
            Effect::Button3d(_) => t("3D button"),
            Effect::StainedGlass(_) => t("Stained glass"),
            Effect::TiltShift { .. } => t("Tilt-shift (miniature)"),
        }
    }

    /// Whether each output pixel depends on its neighbours, so that a preview must show the
    /// image at full resolution rather than scaled down.
    fn spatial(&self) -> bool {
        matches!(
            self,
            Effect::Sharpen(_)
                | Effect::Blur(_)
                | Effect::Median(_)
                | Effect::Emboss
                | Effect::Edges
                | Effect::OilPaint(_)
                | Effect::Explosion(_)
                | Effect::Pixelize(_)
                | Effect::StainedGlass(_)
        )
    }

    /// The controls of the effect's settings; true when one changed.
    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let slider =
            |ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, label: &str| {
                ui.add(egui::Slider::new(value, range).text(t(label))).changed()
            };
        match self {
            Effect::Corrections(c) => {
                changed |= slider(ui, &mut c.brightness, -100.0..=100.0, "Brightness");
                changed |= slider(ui, &mut c.contrast, -100.0..=100.0, "Contrast");
                changed |= slider(ui, &mut c.gamma, 0.1..=5.0, "Gamma");
                changed |= slider(ui, &mut c.saturation, 0.0..=200.0, "Saturation");
                for (value, channel) in c.balance.iter_mut().zip(Channel::COLORS) {
                    changed |=
                        ui.add(egui::Slider::new(value, -100.0..=100.0).text(channel.name())).changed();
                }
            }
            Effect::BrightnessContrast { brightness, contrast } => {
                changed |= slider(ui, brightness, -100.0..=100.0, "Brightness");
                changed |= slider(ui, contrast, -100.0..=100.0, "Contrast");
            }
            Effect::Saturation(value) => {
                changed |=
                    ui.add(egui::Slider::new(value, 0.0..=200.0).suffix("%").text(t("Saturation"))).changed();
            }
            Effect::Temperature(value) => {
                changed |= slider(ui, value, -100.0..=100.0, "Temperature");
                ui.small(t("Negative: cool · Positive: warm"));
            }
            Effect::Posterize(levels) => {
                changed |= ui.add(egui::Slider::new(levels, 2..=32).text(t("Levels per channel"))).changed();
            }
            Effect::InvertChannel(channel) => {
                for option in Channel::COLORS {
                    changed |= ui.radio_value(channel, option, option.name()).changed();
                }
            }
            Effect::ShowChannel(channel) => {
                for option in [Channel::Red, Channel::Green, Channel::Blue, Channel::Alpha] {
                    changed |= ui.radio_value(channel, option, option.name()).changed();
                }
            }
            Effect::SwapChannels(order) => {
                for (option, label) in SWAPS {
                    changed |= ui.radio_value(order, option, label).changed();
                }
            }
            Effect::ReduceColors { colors, dither } => {
                ui.horizontal(|ui| {
                    for option in [2, 16, 256] {
                        let label = if option == 2 { t("2 (black and white)") } else { option.to_string() };
                        changed |= ui.radio_value(colors, option, label).changed();
                    }
                });
                changed |= ui.checkbox(dither, t("Floyd–Steinberg dithering")).changed();
            }
            Effect::ReplaceColor { from, to, tolerance } => {
                ui.horizontal(|ui| {
                    ui.label(t("Color to replace"));
                    changed |= ui.color_edit_button_srgb(from).changed();
                    ui.label(t("New color"));
                    changed |= ui.color_edit_button_srgb(to).changed();
                });
                changed |= ui.add(egui::Slider::new(tolerance, 0..=255).text(t("Tolerance"))).changed();
            }
            Effect::Transparency { by_color, color, tolerance, opacity } => {
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(by_color, t("Make this color transparent")).changed();
                    changed |= ui.color_edit_button_srgb(color).changed();
                });
                ui.add_enabled_ui(*by_color, |ui| {
                    changed |= ui.add(egui::Slider::new(tolerance, 0..=255).text(t("Tolerance"))).changed();
                });
                changed |=
                    ui.add(egui::Slider::new(opacity, 0.0..=100.0).suffix("%").text(t("Opacity"))).changed();
            }
            Effect::RedEye(color) => {
                for (option, label) in [
                    (EyeColor::Red, t("Red eyes")),
                    (EyeColor::Green, t("Green eyes")),
                    (EyeColor::Yellow, t("Yellow eyes")),
                ] {
                    changed |= ui.radio_value(color, option, label).changed();
                }
                ui.small(t("Works inside the selection: select the eyes first."));
            }
            Effect::ColorOverlay { color, opacity } => {
                ui.horizontal(|ui| {
                    ui.label(t("Color"));
                    changed |= ui.color_edit_button_srgb(color).changed();
                });
                changed |=
                    ui.add(egui::Slider::new(opacity, 5.0..=100.0).suffix("%").text(t("Opacity"))).changed();
                ui.small(t("With a selection, only the selected area is highlighted."));
            }
            Effect::Sharpen(amount) => {
                changed |= ui.add(egui::Slider::new(amount, 1..=99).text(t("Amount"))).changed();
            }
            Effect::Blur(sigma) => changed |= slider(ui, sigma, 0.5..=30.0, "Radius"),
            Effect::Median(radius) | Effect::OilPaint(radius) => {
                changed |= ui.add(egui::Slider::new(radius, 1..=6).text(t("Radius"))).changed();
            }
            Effect::Explosion(amount) => {
                changed |= ui.add(egui::Slider::new(amount, 1..=50).text(t("Amount"))).changed();
            }
            Effect::Pixelize(size) | Effect::StainedGlass(size) => {
                changed |= ui.add(egui::Slider::new(size, 3..=100).text(t("Cell size"))).changed();
            }
            Effect::Button3d(width) => {
                changed |= ui.add(egui::Slider::new(width, 1..=200).text(t("Border width"))).changed();
            }
            Effect::TiltShift { focus, blur, saturation } => {
                changed |= ui.checkbox(&mut focus.circle, t("Round sharp area")).changed();
                changed |= slider(ui, &mut focus.center, 0.0..=1.0, "Position of the sharp area");
                changed |= slider(ui, &mut focus.size, 0.05..=0.9, "Size of the sharp area");
                changed |= slider(ui, blur, 1.0..=20.0, "Blur");
                changed |= slider(ui, saturation, 50.0..=200.0, "Saturation");
            }
            Effect::Grayscale
            | Effect::Sepia
            | Effect::Negative
            | Effect::AutoLevels
            | Effect::Emboss
            | Effect::Edges => {}
        }
        changed
    }
}

/// The effect applied to the whole image.
pub fn apply(source: &RgbaImage, effect: Effect) -> RgbaImage {
    match effect {
        Effect::AutoLevels => colors::auto_levels(source),
        Effect::ReduceColors { colors, dither } => colors::reduce_colors(source, colors, dither),
        Effect::Sharpen(amount) => filters::sharpen(source, amount),
        Effect::Blur(sigma) => filters::blur(source, sigma),
        Effect::Median(radius) => filters::median(source, radius),
        Effect::Emboss => filters::emboss(source),
        Effect::Edges => filters::edges(source),
        Effect::OilPaint(radius) => filters::oil_paint(source, radius),
        Effect::Explosion(amount) => filters::explosion(source, amount),
        Effect::Pixelize(size) => filters::pixelize(source, size),
        Effect::Button3d(width) => filters::button_3d(source, width),
        Effect::StainedGlass(size) => filters::stained_glass(source, size),
        Effect::TiltShift { focus, blur, saturation } => filters::tilt_shift(source, focus, blur, saturation),
        _ => {
            let mut result = source.clone();
            for pixel in result.pixels_mut() {
                pixel.0 = point(effect, pixel.0.map(f32::from)).map(|v| v.round().clamp(0.0, 255.0) as u8);
            }
            result
        }
    }
}

/// The effect applied to `area` only (inside the selection's shape, or outside it when
/// inverted), or to the whole image without one.
pub fn apply_in(source: &RgbaImage, effect: Effect, area: Option<Area>) -> RgbaImage {
    let Some(area) = area.filter(|a| a.crop.w > 0 && a.crop.h > 0) else {
        return apply(source, effect);
    };
    if area.inverted {
        return selection::blend(source, &apply(source, effect), area);
    }
    let c = area.crop;
    let inside = image::imageops::crop_imm(source, c.x, c.y, c.w, c.h).to_image();
    let mut edited = apply(&inside, effect);
    if !area.is_plain_rectangle() {
        edited = selection::blend(&inside, &edited, Area { crop: Crop { x: 0, y: 0, ..c }, ..area });
    }
    let mut result = source.clone();
    image::imageops::replace(&mut result, &edited, i64::from(c.x), i64::from(c.y));
    result
}

fn luminance(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Whether `[r, g, b]` lies within `tolerance` of `color` in every channel.
fn near([r, g, b]: [f32; 3], color: [u8; 3], tolerance: u8) -> bool {
    [r, g, b].iter().zip(color).all(|(v, c)| (v - f32::from(c)).abs() <= f32::from(tolerance))
}

/// A per-pixel effect on one RGBA pixel.
fn point(effect: Effect, [r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let rgb = |[r, g, b]: [f32; 3]| [r, g, b, a];
    match effect {
        Effect::Grayscale => rgb([luminance(r, g, b); 3]),
        Effect::Negative => rgb([255.0 - r, 255.0 - g, 255.0 - b]),
        Effect::InvertChannel(channel) => {
            let mut out = [r, g, b, a];
            out[channel.index()] = 255.0 - out[channel.index()];
            out
        }
        Effect::SwapChannels(order) => {
            let source = [r, g, b];
            rgb(order.map(|i| source[i]))
        }
        Effect::ShowChannel(Channel::Alpha) => [a, a, a, 255.0],
        Effect::ShowChannel(channel) => rgb([[r, g, b][channel.index()]; 3]),
        Effect::Corrections(c) => {
            let balanced = [r, g, b].into_iter().zip(c.balance).map(|(v, k)| v + k * 2.55);
            let contrast = c.contrast.clamp(-100.0, 100.0) * 2.55;
            let factor = 259.0 * (contrast + 255.0) / (255.0 * (259.0 - contrast));
            let mut out = [0.0; 3];
            for (target, v) in out.iter_mut().zip(balanced) {
                let v = (factor * (v - 128.0) + 128.0 + c.brightness * 2.55).clamp(0.0, 255.0);
                *target = 255.0 * (v / 255.0).powf(1.0 / c.gamma.max(0.01));
            }
            let gray = luminance(out[0], out[1], out[2]);
            rgb(out.map(|v| gray + (v - gray) * c.saturation / 100.0))
        }
        Effect::BrightnessContrast { brightness, contrast } => {
            let c = contrast.clamp(-100.0, 100.0) * 2.55;
            let factor = 259.0 * (c + 255.0) / (255.0 * (259.0 - c));
            rgb([r, g, b].map(|v| factor * (v - 128.0) + 128.0 + brightness * 2.55))
        }
        Effect::Saturation(amount) => {
            let gray = luminance(r, g, b);
            rgb([r, g, b].map(|v| gray + (v - gray) * amount / 100.0))
        }
        Effect::Temperature(amount) => rgb([r + amount * 0.6, g + amount * 0.1, b - amount * 0.6]),
        Effect::Posterize(levels) => {
            let steps = f32::from(levels.clamp(2, 32) - 1);
            rgb([r, g, b].map(|v| (v * steps / 255.0).round() * 255.0 / steps))
        }
        Effect::Sepia => rgb([
            0.393 * r + 0.769 * g + 0.189 * b,
            0.349 * r + 0.686 * g + 0.168 * b,
            0.272 * r + 0.534 * g + 0.131 * b,
        ]),
        Effect::ReplaceColor { from, to, tolerance } => {
            if near([r, g, b], from, tolerance) {
                rgb(to.map(f32::from))
            } else {
                [r, g, b, a]
            }
        }
        Effect::ColorOverlay { color, opacity } => {
            let k = opacity / 100.0;
            let source = [r, g, b];
            rgb(std::array::from_fn(|i| source[i] + (f32::from(color[i]) - source[i]) * k))
        }
        Effect::Transparency { by_color, color, tolerance, opacity } => {
            if by_color && near([r, g, b], color, tolerance) {
                [r, g, b, 0.0]
            } else {
                [r, g, b, a * opacity / 100.0]
            }
        }
        Effect::RedEye(color) => {
            let (dominant, others) = match color {
                EyeColor::Red => (r, (g + b) / 2.0),
                EyeColor::Green => (g, (r + b) / 2.0),
                EyeColor::Yellow => ((r + g) / 2.0, b),
            };
            if dominant > 60.0 && dominant > others * 1.6 {
                let dark = match color {
                    EyeColor::Red => [others, g, b],
                    EyeColor::Green => [r, others, b],
                    EyeColor::Yellow => [b * 0.8, b * 0.8, b * 0.8],
                };
                rgb(dark)
            } else {
                [r, g, b, a]
            }
        }
        _ => [r, g, b, a],
    }
}

/// The Effects dialog: a choice among every effect, its settings, and a before and after
/// preview. Spatial effects preview a full-resolution detail, the others the whole image.
pub struct Adjustment {
    catalog: Vec<Effect>,
    selected: usize,
    /// The whole image (or selection) scaled down, and a full-resolution detail of its centre.
    overview: RgbaImage,
    detail: RgbaImage,
    on_selection: bool,
    before: Option<(bool, egui::TextureHandle)>,
    after: Option<egui::TextureHandle>,
}

const PREVIEW: (u32, u32) = (300, 220);

impl Adjustment {
    pub fn new(source: &RgbaImage, region: Option<Crop>, catalog: Vec<Effect>, selected: usize) -> Self {
        let area = region.unwrap_or(Crop { x: 0, y: 0, w: source.width(), h: source.height() });
        let inside = image::imageops::crop_imm(source, area.x, area.y, area.w, area.h);
        let (w, h) = (PREVIEW.0.min(area.w), PREVIEW.1.min(area.h));
        let detail =
            image::imageops::crop_imm(source, area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h)
                .to_image();
        Self {
            overview: image::imageops::thumbnail(&*inside, PREVIEW.0, PREVIEW.1),
            detail,
            on_selection: region.is_some(),
            selected: selected.min(catalog.len().saturating_sub(1)),
            catalog,
            before: None,
            after: None,
        }
    }
    pub fn effect(&self) -> Effect {
        self.catalog[self.selected]
    }
    /// Every effect with the settings last chosen in this dialog.
    pub fn catalog(&self) -> &[Effect] {
        &self.catalog
    }
    /// Shows the dialog; true when the user applies the effect.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        egui::ComboBox::from_id_salt("effect-choice")
            .width(260.0)
            .height(600.0)
            .selected_text(self.effect().name())
            .show_ui(ui, |ui| {
                for (index, effect) in self.catalog.iter().enumerate() {
                    changed |= ui.selectable_value(&mut self.selected, index, effect.name()).changed();
                }
            });
        ui.add_space(4.0);
        changed |= self.catalog[self.selected].controls(ui);
        let effect = self.effect();
        let spatial = effect.spatial();
        let base = if spatial { &self.detail } else { &self.overview };
        if self.before.as_ref().is_none_or(|(detail, _)| *detail != spatial) {
            self.before = Some((spatial, texture(ui.ctx(), "effect-before", base)));
            changed = true;
        }
        if changed || self.after.is_none() {
            let preview = texture(ui.ctx(), "effect-after", &apply(base, effect));
            self.after = Some(preview);
        }
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            for (label, handle) in
                [(t("Before"), self.before.as_ref().map(|b| &b.1)), (t("After"), self.after.as_ref())]
            {
                ui.vertical(|ui| {
                    ui.small(label);
                    if let Some(handle) = handle {
                        ui.image((handle.id(), handle.size_vec2()));
                    }
                });
            }
        });
        if spatial {
            ui.small(t("The preview shows a detail at 100%."));
        }
        if self.on_selection {
            ui.small(t("The effect applies to the selection."));
        }
        ui.button(t("Apply")).clicked()
    }
}

fn texture(ctx: &egui::Context, name: &str, pixels: &RgbaImage) -> egui::TextureHandle {
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        pixels.as_raw(),
    );
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::Shape;
    #[test]
    fn adjustments_preserve_alpha_and_neutral_values() {
        let source = RgbaImage::from_pixel(1, 1, image::Rgba([40, 120, 210, 71]));
        for effect in [
            Effect::BrightnessContrast { brightness: 0.0, contrast: 0.0 },
            Effect::Saturation(100.0),
            Effect::Temperature(0.0),
            Effect::Corrections(Corrections::default()),
            Effect::Transparency { by_color: false, color: [0; 3], tolerance: 0, opacity: 100.0 },
            Effect::RedEye(EyeColor::Red),
        ] {
            assert_eq!(apply(&source, effect), source);
        }
        assert_eq!(apply(&apply(&source, Effect::Negative), Effect::Negative), source);
        let gray = apply(&source, Effect::Saturation(0.0));
        assert_eq!(gray[(0, 0)][0], gray[(0, 0)][2]);
        assert_eq!(apply(&source, Effect::Posterize(2))[(0, 0)].0, [0, 0, 255, 71]);
        for effect in [
            Effect::Temperature(100.0),
            Effect::Saturation(200.0),
            Effect::BrightnessContrast { brightness: 100.0, contrast: 100.0 },
        ] {
            assert_eq!(apply(&source, effect)[(0, 0)][3], 71);
        }
    }
    #[test]
    fn colors_and_transparency() {
        let source = RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 255, 37]));
        assert_eq!(apply(&source, Effect::Sepia).get_pixel(0, 0).0, [255, 255, 239, 37]);
        let red = RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 128]));
        assert_eq!(apply(&red, Effect::Grayscale).get_pixel(0, 0).0, [54, 54, 54, 128]);
        assert_eq!(red.get_pixel(0, 0).0, [255, 0, 0, 128]);
    }
    #[test]
    fn channel_operations() {
        let source = RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 40]));
        let pixel = |effect| apply(&source, effect).get_pixel(0, 0).0;
        assert_eq!(pixel(Effect::InvertChannel(Channel::Green)), [10, 235, 30, 40]);
        assert_eq!(pixel(Effect::SwapChannels([2, 1, 0])), [30, 20, 10, 40]);
        assert_eq!(pixel(Effect::SwapChannels([1, 2, 0])), [20, 30, 10, 40]);
        assert_eq!(pixel(Effect::ShowChannel(Channel::Blue)), [30, 30, 30, 40]);
        assert_eq!(pixel(Effect::ShowChannel(Channel::Alpha)), [40, 40, 40, 255]);
    }
    #[test]
    fn corrections_gamma_and_balance() {
        let source = RgbaImage::from_pixel(1, 1, image::Rgba([64, 128, 192, 255]));
        let gamma = Corrections { gamma: 2.0, ..Corrections::default() };
        let brighter = apply(&source, Effect::Corrections(gamma)).get_pixel(0, 0).0;
        assert!(brighter[0] > 64 && brighter[1] > 128 && brighter[2] > 192);
        let red = Corrections { balance: [100.0, 0.0, 0.0], ..Corrections::default() };
        assert_eq!(apply(&source, Effect::Corrections(red)).get_pixel(0, 0).0, [255, 128, 192, 255]);
    }
    #[test]
    fn replace_and_transparent_colors_use_the_tolerance() {
        let source = RgbaImage::from_fn(3, 1, |x, _| image::Rgba([250 - x as u8 * 20, 250, 250, 200]));
        let replaced =
            apply(&source, Effect::ReplaceColor { from: [255, 255, 255], to: [1, 2, 3], tolerance: 10 });
        assert_eq!(replaced.get_pixel(0, 0).0, [1, 2, 3, 200]);
        assert_eq!(replaced.get_pixel(1, 0).0, [230, 250, 250, 200]);
        let clear = apply(
            &source,
            Effect::Transparency { by_color: true, color: [250, 250, 250], tolerance: 25, opacity: 50.0 },
        );
        assert_eq!(clear.get_pixel(1, 0)[3], 0);
        assert_eq!(clear.get_pixel(2, 0)[3], 100);
    }
    #[test]
    fn color_overlay_mixes_toward_the_color() {
        let source = RgbaImage::from_pixel(1, 1, image::Rgba([0, 100, 200, 9]));
        let mixed = apply(&source, Effect::ColorOverlay { color: [200, 100, 0], opacity: 50.0 });
        assert_eq!(mixed.get_pixel(0, 0).0, [100, 100, 100, 9]);
    }

    #[test]
    fn red_eye_darkens_only_red_pixels() {
        let source = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                image::Rgba([220, 40, 50, 255])
            } else {
                image::Rgba([180, 150, 140, 255])
            }
        });
        let fixed = apply(&source, Effect::RedEye(EyeColor::Red));
        assert_eq!(fixed.get_pixel(0, 0).0, [45, 40, 50, 255]);
        assert_eq!(fixed.get_pixel(1, 0), source.get_pixel(1, 0));
    }
    #[test]
    fn effects_stay_inside_the_selection() {
        let source = RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        let area = Area { crop: Crop { x: 1, y: 1, w: 2, h: 2 }, shape: Shape::Rectangle, inverted: false };
        let result = apply_in(&source, Effect::Negative, Some(area));
        assert_eq!(result.get_pixel(1, 2).0, [245, 235, 225, 255]);
        assert_eq!(result.get_pixel(0, 0), source.get_pixel(0, 0));
        assert_eq!(result.get_pixel(3, 3), source.get_pixel(3, 3));
        let outside = apply_in(&source, Effect::Negative, Some(Area { inverted: true, ..area }));
        assert_eq!(outside.get_pixel(1, 2), source.get_pixel(1, 2));
        assert_eq!(outside.get_pixel(0, 0).0, [245, 235, 225, 255]);
        let big = RgbaImage::from_pixel(10, 10, image::Rgba([10, 20, 30, 255]));
        let ellipse =
            Area { crop: Crop { x: 0, y: 0, w: 10, h: 10 }, shape: Shape::Ellipse, inverted: false };
        let round = apply_in(&big, Effect::Negative, Some(ellipse));
        assert_eq!(round.get_pixel(5, 5).0, [245, 235, 225, 255]);
        assert_eq!(round.get_pixel(0, 0), big.get_pixel(0, 0));
    }
    #[test]
    fn every_kind_appears_once_in_the_catalog() {
        let catalog = catalog();
        for (index, effect) in catalog.iter().enumerate() {
            assert_eq!(position(&catalog, *effect), index);
            assert!(!effect.name().is_empty());
        }
    }
}
