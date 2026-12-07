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

/// Tone curves: control points (input, output) for the colour channels together (index 0) and
/// for red, green and blue (1 to 3), sorted by input. Each channel's own curve is applied first,
/// then the shared one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curves {
    points: [[[u8; 2]; Curves::MAX]; 4],
    counts: [u8; 4],
}

impl Default for Curves {
    fn default() -> Self {
        let mut points = [[[0; 2]; Curves::MAX]; 4];
        for channel in &mut points {
            channel[1] = [255, 255];
        }
        Self { points, counts: [2; 4] }
    }
}

impl Curves {
    pub const MAX: usize = 12;
    pub fn points(&self, channel: usize) -> &[[u8; 2]] {
        &self.points[channel][..usize::from(self.counts[channel])]
    }
    /// Replaces the points of `channel`: sorted by input, one per input, at most [`Self::MAX`],
    /// and at least one.
    pub fn set(&mut self, channel: usize, points: &[[u8; 2]]) {
        let mut sorted = points.to_vec();
        sorted.sort_by_key(|p| p[0]);
        sorted.dedup_by_key(|p| p[0]);
        sorted.truncate(Self::MAX);
        if sorted.is_empty() {
            sorted.push([0, 0]);
        }
        self.points[channel][..sorted.len()].copy_from_slice(&sorted);
        self.counts[channel] = sorted.len() as u8;
    }
    /// The output of every input value of `channel`'s curve: a monotone cubic through the points
    /// (Fritsch–Carlson), flat before the first point and after the last.
    pub fn table(&self, channel: usize) -> [u8; 256] {
        let points = self.points(channel);
        let xs: Vec<f32> = points.iter().map(|p| f32::from(p[0])).collect();
        let ys: Vec<f32> = points.iter().map(|p| f32::from(p[1])).collect();
        let n = points.len();
        let mut table = [0u8; 256];
        if n == 1 {
            return [points[0][1]; 256];
        }
        let delta: Vec<f32> = (0..n - 1).map(|k| (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k])).collect();
        let mut m = vec![0.0f32; n];
        m[0] = delta[0];
        m[n - 1] = delta[n - 2];
        for k in 1..n - 1 {
            m[k] = if delta[k - 1] * delta[k] <= 0.0 { 0.0 } else { (delta[k - 1] + delta[k]) / 2.0 };
        }
        for k in 0..n - 1 {
            if delta[k] == 0.0 {
                m[k] = 0.0;
                m[k + 1] = 0.0;
            } else {
                let (a, b) = (m[k] / delta[k], m[k + 1] / delta[k]);
                let s = a * a + b * b;
                if s > 9.0 {
                    let t = 3.0 / s.sqrt();
                    m[k] = t * a * delta[k];
                    m[k + 1] = t * b * delta[k];
                }
            }
        }
        for (x, out) in table.iter_mut().enumerate() {
            let x = x as f32;
            let y = if x <= xs[0] {
                ys[0]
            } else if x >= xs[n - 1] {
                ys[n - 1]
            } else {
                let k = xs.iter().rposition(|&xk| xk <= x).unwrap_or(0).min(n - 2);
                let h = xs[k + 1] - xs[k];
                let t = (x - xs[k]) / h;
                let (t2, t3) = (t * t, t * t * t);
                (2.0 * t3 - 3.0 * t2 + 1.0) * ys[k]
                    + (t3 - 2.0 * t2 + t) * h * m[k]
                    + (-2.0 * t3 + 3.0 * t2) * ys[k + 1]
                    + (t3 - t2) * h * m[k + 1]
            };
            *out = y.round().clamp(0.0, 255.0) as u8;
        }
        table
    }
    /// The red, green and blue tables with each channel's curve followed by the shared one.
    pub fn tables(&self) -> [[u8; 256]; 3] {
        let shared = self.table(0);
        std::array::from_fn(|c| self.table(c + 1).map(|v| shared[usize::from(v)]))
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
    Curves(Curves),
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
        Effect::Curves(Curves::default()),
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
            Effect::Curves(_) => t("Curves"),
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

    /// The controls of the effect's settings; true when one changed. `histogram` holds the red,
    /// green, blue and luminance counts of the image the effect applies to.
    fn controls(&mut self, ui: &mut egui::Ui, histogram: &[[u32; 256]; 4]) -> bool {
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
            Effect::Curves(curves) => changed |= curves_editor(ui, curves, histogram),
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
        Effect::Curves(curves) => {
            let tables = curves.tables();
            let mut result = source.clone();
            for pixel in result.pixels_mut() {
                for (value, table) in pixel.0.iter_mut().zip(&tables) {
                    *value = table[usize::from(*value)];
                }
            }
            result
        }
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
    histogram: [[u32; 256]; 4],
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
        let overview = crate::pixels::fit_within(&*inside, PREVIEW.0, PREVIEW.1);
        Self {
            histogram: colors::histogram(&overview, None),
            overview,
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
        changed |= self.catalog[self.selected].controls(ui, &self.histogram);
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

/// The curve of one channel drawn over its histogram: a drag moves the nearest point, a click
/// adds one, a right-click removes one. True when the curves changed.
fn curves_editor(ui: &mut egui::Ui, curves: &mut Curves, histogram: &[[u32; 256]; 4]) -> bool {
    use egui::{pos2, Color32, Stroke};
    let id = ui.id().with("curves");
    let mut changed = false;
    let mut channel: usize = ui.data(|d| d.get_temp(id.with("channel"))).unwrap_or(0);
    ui.horizontal(|ui| {
        ui.radio_value(&mut channel, 0, "RGB");
        for (index, option) in Channel::COLORS.into_iter().enumerate() {
            ui.radio_value(&mut channel, index + 1, option.name());
        }
        if ui.button(t("Reset")).clicked() {
            curves.set(channel, &[[0, 0], [255, 255]]);
            changed = true;
        }
    });
    ui.data_mut(|d| d.insert_temp(id.with("channel"), channel));
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(200.0), egui::Sense::click_and_drag());
    let to_screen = |[x, y]: [u8; 2]| {
        pos2(
            rect.left() + f32::from(x) / 255.0 * rect.width(),
            rect.bottom() - f32::from(y) / 255.0 * rect.height(),
        )
    };
    let from_screen = |p: egui::Pos2| {
        let v = |t: f32| (t * 255.0).round().clamp(0.0, 255.0) as u8;
        [v((p.x - rect.left()) / rect.width()), v((rect.bottom() - p.y) / rect.height())]
    };
    let mut points = curves.points(channel).to_vec();
    let nearest = |points: &[[u8; 2]], p: egui::Pos2| {
        points
            .iter()
            .enumerate()
            .map(|(i, &q)| (i, to_screen(q).distance(p)))
            .filter(|&(_, d)| d <= 8.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let drag_id = id.with("drag");
    let insert = |points: &mut Vec<[u8; 2]>, point: [u8; 2]| {
        if points.len() >= Curves::MAX || points.iter().any(|p| p[0] == point[0]) {
            return None;
        }
        let index = points.iter().position(|p| p[0] > point[0]).unwrap_or(points.len());
        points.insert(index, point);
        Some(index)
    };
    if let Some(p) = response.interact_pointer_pos() {
        if response.drag_started_by(egui::PointerButton::Primary) {
            let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            let index = nearest(&points, start).or_else(|| insert(&mut points, from_screen(start)));
            ui.data_mut(|d| d.insert_temp(drag_id, index));
        }
        let dragging: Option<usize> = ui.data(|d| d.get_temp(drag_id)).flatten();
        if let Some(index) = dragging.filter(|&i| i < points.len() && response.dragged()) {
            let [x, y] = from_screen(p);
            let low = if index == 0 { 0 } else { points[index - 1][0].saturating_add(1) };
            let high = points.get(index + 1).map_or(255, |q| q[0].saturating_sub(1));
            points[index] = [x.clamp(low, high.max(low)), y];
        } else if response.clicked() && nearest(&points, p).is_none() {
            insert(&mut points, from_screen(p));
        } else if response.secondary_clicked() && points.len() > 2 {
            if let Some(index) = nearest(&points, p) {
                points.remove(index);
            }
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<Option<usize>>(drag_id));
    }
    if points != curves.points(channel) {
        curves.set(channel, &points);
        changed = true;
    }
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
    let counts = &histogram[if channel == 0 { 3 } else { channel - 1 }];
    let peak = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    let bar = match channel {
        1 => Color32::from_rgba_unmultiplied(220, 60, 60, 70),
        2 => Color32::from_rgba_unmultiplied(60, 190, 60, 70),
        3 => Color32::from_rgba_unmultiplied(70, 110, 230, 70),
        _ => visuals.weak_text_color().gamma_multiply(0.35),
    };
    for (x, &count) in counts.iter().enumerate() {
        let height = (count as f32 / peak).sqrt() * rect.height();
        let left = rect.left() + x as f32 / 256.0 * rect.width();
        painter.rect_filled(
            egui::Rect::from_min_max(
                pos2(left, rect.bottom() - height),
                pos2(left + rect.width() / 256.0, rect.bottom()),
            ),
            0.0,
            bar,
        );
    }
    let grid = Stroke::new(1.0_f32, visuals.weak_text_color().gamma_multiply(0.3));
    for step in 1..4 {
        let f = step as f32 / 4.0;
        painter.vline(rect.left() + rect.width() * f, rect.y_range(), grid);
        painter.hline(rect.x_range(), rect.top() + rect.height() * f, grid);
    }
    painter.line_segment([rect.left_bottom(), rect.right_top()], grid);
    let line = match channel {
        1 => Color32::from_rgb(230, 70, 70),
        2 => Color32::from_rgb(70, 200, 70),
        3 => Color32::from_rgb(90, 130, 255),
        _ => visuals.strong_text_color(),
    };
    let table = curves.table(channel);
    let curve: Vec<egui::Pos2> = (0..=255u8).map(|x| to_screen([x, table[usize::from(x)]])).collect();
    painter.add(egui::Shape::line(curve, Stroke::new(2.0_f32, line)));
    for &point in curves.points(channel) {
        painter.circle(to_screen(point), 4.5, visuals.extreme_bg_color, Stroke::new(1.5_f32, line));
    }
    painter.rect_stroke(rect, 0.0, visuals.widgets.noninteractive.bg_stroke, egui::StrokeKind::Inside);
    ui.small(t("Drag a point to move it; click to add one, right-click to remove it."));
    changed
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
    fn curves_interpolate_without_overshoot_and_compose() {
        let mut curves = Curves::default();
        assert_eq!(curves.table(0), std::array::from_fn(|i| i as u8));
        curves.set(0, &[[255, 255], [0, 0], [64, 128], [64, 10]]);
        assert_eq!(curves.points(0), &[[0, 0], [64, 128], [255, 255]]);
        let table = curves.table(0);
        assert_eq!((table[0], table[64], table[255]), (0, 128, 255));
        assert!(table.windows(2).all(|w| w[0] <= w[1]), "monotone points give a monotone curve");
        curves.set(1, &[[0, 255], [255, 0]]);
        curves.set(0, &[[0, 0], [255, 255]]);
        let source = RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 40]));
        assert_eq!(apply(&source, Effect::Curves(curves)).get_pixel(0, 0).0, [245, 20, 30, 40]);
        let mut flat = Curves::default();
        flat.set(2, &[[0, 100], [100, 100], [200, 200], [255, 200]]);
        let table = flat.table(2);
        assert!(table[..=100].iter().all(|&v| v == 100) && table[200..].iter().all(|&v| v == 200));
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
