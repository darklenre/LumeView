//! Text styling applied to a rasterised text mask: synthetic bold and italic, underline and
//! strikethrough, an outline, a background box or speech bubble, opacity and rotation. Also the
//! placeholders that text can contain.

use crate::geometry;
use image::{GrayImage, Luma, Rgba, RgbaImage};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    /// Share of the free space placed before a line.
    pub fn factor(self) -> f32 {
        match self {
            Align::Left => 0.0,
            Align::Center => 0.5,
            Align::Right => 1.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Background {
    #[default]
    None,
    Box,
    /// An ellipse with a tail at its lower left, as in comics.
    Bubble,
}

/// Where the text goes when applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Placement {
    #[default]
    OnImage,
    /// A band added above the image holds the text.
    Above,
    /// A band added below the image holds the text.
    Below,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub align: Align,
    /// Text opacity in percent.
    pub opacity: f32,
    /// Outline width in pixels; 0 draws none.
    pub outline: u32,
    pub outline_color: [u8; 3],
    pub background: Background,
    pub background_color: [u8; 3],
    /// Background opacity in percent.
    pub background_opacity: f32,
    /// Clockwise rotation in degrees.
    pub rotation: f32,
    pub placement: Placement,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            align: Align::Left,
            opacity: 100.0,
            outline: 0,
            outline_color: [0; 3],
            background: Background::None,
            background_color: [255; 3],
            background_opacity: 100.0,
            rotation: 0.0,
            placement: Placement::OnImage,
        }
    }
}

/// One laid-out line of text in mask pixels: its horizontal extent and baseline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Line {
    pub left: f32,
    pub right: f32,
    pub baseline: f32,
}

/// Grows the mask by `radius` pixels in every direction (a disc-shaped maximum filter).
fn dilate(mask: &GrayImage, radius: u32) -> GrayImage {
    if radius == 0 {
        return mask.clone();
    }
    let r = radius as i64;
    let (w, h) = mask.dimensions();
    let offsets: Vec<(i64, i64)> = (-r..=r)
        .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
        .filter(|(dx, dy)| dx * dx + dy * dy <= r * r)
        .collect();
    GrayImage::from_fn(w, h, |x, y| {
        let mut best = 0;
        for &(dx, dy) in &offsets {
            let (sx, sy) = (i64::from(x) + dx, i64::from(y) + dy);
            if sx >= 0 && sy >= 0 && sx < i64::from(w) && sy < i64::from(h) {
                best = best.max(mask.get_pixel(sx as u32, sy as u32)[0]);
                if best == 255 {
                    break;
                }
            }
        }
        Luma([best])
    })
}

/// The mask moved into a larger one with `margin` free pixels on every side.
fn pad(mask: &GrayImage, margin: u32) -> GrayImage {
    let mut out = GrayImage::new(mask.width() + 2 * margin, mask.height() + 2 * margin);
    image::imageops::replace(&mut out, mask, i64::from(margin), i64::from(margin));
    out
}

/// Fills the rectangle (in mask pixels, clipped) with full coverage.
fn fill_rect(mask: &mut GrayImage, left: f32, top: f32, right: f32, bottom: f32) {
    let (w, h) = (mask.width() as f32, mask.height() as f32);
    let (x0, x1) = (left.max(0.0).round() as u32, right.min(w).round() as u32);
    let (y0, y1) =
        (top.max(0.0).round() as u32, bottom.min(h).round().max(top.max(0.0).round() + 1.0) as u32);
    for y in y0..y1.min(mask.height()) {
        for x in x0..x1 {
            mask.put_pixel(x, y, Luma([255]));
        }
    }
}

/// Coverage of a speech bubble filling a `w`×`h` canvas: an ellipse in the upper part and a tail
/// reaching the lower left corner. Four samples per pixel smooth the edge.
fn bubble(w: u32, h: u32, tail: f32) -> GrayImage {
    let (cx, cy) = (w as f32 / 2.0, (h as f32 - tail) / 2.0);
    let (rx, ry) = (w as f32 / 2.0 - 1.0, (h as f32 - tail) / 2.0 - 1.0);
    let inside = |x: f32, y: f32| {
        let (u, v) = ((x - cx) / rx, (y - cy) / ry);
        if u * u + v * v <= 1.0 {
            return true;
        }
        // The tail: a triangle from two points on the lower edge of the ellipse to the corner.
        let (ax, ay) = (cx - rx * 0.45, cy + ry * 0.75);
        let (bx, by) = (cx - rx * 0.1, cy + ry * 0.95);
        let (tx, ty) = (cx - rx * 0.75, h as f32 - 1.0);
        let sign = |px: f32, py: f32, qx: f32, qy: f32, rx2: f32, ry2: f32| {
            (px - rx2) * (qy - ry2) - (qx - rx2) * (py - ry2)
        };
        let d1 = sign(x, y, ax, ay, bx, by);
        let d2 = sign(x, y, bx, by, tx, ty);
        let d3 = sign(x, y, tx, ty, ax, ay);
        let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(negative && positive)
    };
    GrayImage::from_fn(w, h, |x, y| {
        let hits = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
            .iter()
            .filter(|(dx, dy)| inside(x as f32 + dx, y as f32 + dy))
            .count();
        Luma([(hits * 255 / 4) as u8])
    })
}

/// Composites the styled text. `mask` is the text's coverage, `lines` its lines in mask pixels,
/// `size` the font size in pixels and `color` the text colour.
pub fn render(mask: &GrayImage, lines: &[Line], size: f32, color: [u8; 3], style: &Style) -> RgbaImage {
    let mut mask = mask.clone();
    let stroke = (size * 0.06).max(1.0);
    for line in lines {
        if style.underline {
            let top = line.baseline + size * 0.08;
            fill_rect(&mut mask, line.left, top, line.right, top + stroke);
        }
        if style.strike {
            let top = line.baseline - size * 0.3;
            fill_rect(&mut mask, line.left, top, line.right, top + stroke);
        }
    }
    if style.bold {
        mask = dilate(&mask, (size * 0.035).round().max(1.0) as u32);
    }
    if style.italic {
        let rgba = RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
            Rgba([255, 255, 255, mask.get_pixel(x, y)[0]])
        });
        // A negative angle moves the upper rows right, leaning the letters forward.
        let sheared = geometry::skew(&image::imageops::flip_vertical(&rgba), 12.0, 0.0, [0; 4]);
        let sheared = image::imageops::flip_vertical(&sheared);
        mask =
            GrayImage::from_fn(sheared.width(), sheared.height(), |x, y| Luma([sheared.get_pixel(x, y)[3]]));
    }
    let padding = match style.background {
        Background::None => 0,
        Background::Box => (size * 0.3).round() as u32,
        Background::Bubble => (size * 0.5).round() as u32,
    };
    let text = pad(&mask, style.outline + padding);
    let outline = (style.outline > 0).then(|| dilate(&text, style.outline));
    let (tw, th) = text.dimensions();
    // The canvas, where the text sits, and the background's coverage of it.
    let (w, h, ox, oy, back) = match style.background {
        Background::None => (tw, th, 0, 0, None),
        Background::Box => (tw, th, 0, 0, Some(GrayImage::from_pixel(tw, th, Luma([255])))),
        Background::Bubble => {
            // An ellipse through the corners of the text's rectangle is √2 times as large.
            let tail = (size * 0.9).round() as u32;
            let (bw, bh) = ((tw as f32 * 1.42).ceil() as u32, (th as f32 * 1.42).ceil() as u32);
            let back = bubble(bw, bh + tail, tail as f32);
            (bw, bh + tail, (bw - tw) / 2, (bh - th) / 2, Some(back))
        }
    };
    let at = |mask: &GrayImage, x: u32, y: u32| -> f32 {
        match (x.checked_sub(ox), y.checked_sub(oy)) {
            (Some(x), Some(y)) if x < tw && y < th => f32::from(mask.get_pixel(x, y)[0]) / 255.0,
            _ => 0.0,
        }
    };
    let over = |under: [f32; 4], color: [u8; 3], alpha: f32| -> [f32; 4] {
        let a = alpha + under[3] * (1.0 - alpha);
        if a <= 0.0 {
            return [0.0; 4];
        }
        let mix = |c: u8, u: f32| (f32::from(c) * alpha + u * under[3] * (1.0 - alpha)) / a;
        [mix(color[0], under[0]), mix(color[1], under[1]), mix(color[2], under[2]), a]
    };
    let result = RgbaImage::from_fn(w, h, |x, y| {
        let mut p = [0.0f32; 4];
        if let Some(back) = &back {
            let coverage = back.get_pixel(x, y)[0];
            p = over(
                p,
                style.background_color,
                f32::from(coverage) / 255.0 * style.background_opacity / 100.0,
            );
            if style.background == Background::Bubble {
                // A dark rim where the bubble's coverage changes.
                let edge = [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                    let (nx, ny) = (i64::from(x) + dx, i64::from(y) + dy);
                    let neighbour = if nx < 0 || ny < 0 || nx >= i64::from(w) || ny >= i64::from(h) {
                        0
                    } else {
                        back.get_pixel(nx as u32, ny as u32)[0]
                    };
                    coverage > 0 && neighbour < 128
                });
                if edge {
                    p = over(p, [30, 30, 30], 1.0);
                }
            }
        }
        if let Some(outline) = &outline {
            p = over(p, style.outline_color, at(outline, x, y));
        }
        p = over(p, color, at(&text, x, y) * style.opacity / 100.0);
        Rgba([p[0].round() as u8, p[1].round() as u8, p[2].round() as u8, (p[3] * 255.0).round() as u8])
    });
    if style.rotation.abs() < 0.05 {
        result
    } else {
        geometry::rotate(
            &result,
            geometry::Rotation {
                degrees: style.rotation,
                keep_size: false,
                smooth: true,
                background: [0; 4],
            },
        )
    }
}

/// The image with a band added above (or below) it that holds the styled text, aligned by
/// `style.align`. The band takes the background colour of the style, opaque.
pub fn caption(image: &RgbaImage, text: &RgbaImage, above: bool, style: &Style, size: f32) -> RgbaImage {
    let margin = (size * 0.4).round() as u32;
    let band = text.height() + 2 * margin;
    let width = image.width().max(text.width() + 2 * margin);
    let [r, g, b] = style.background_color;
    let mut out = RgbaImage::from_pixel(width, image.height() + band, Rgba([r, g, b, 255]));
    let image_top = if above { band } else { 0 };
    image::imageops::replace(&mut out, image, i64::from((width - image.width()) / 2), i64::from(image_top));
    let free = width - text.width() - 2 * margin;
    let x = margin + (free as f32 * style.align.factor()).round() as u32;
    let y = if above { margin } else { image.height() + margin };
    image::imageops::overlay(&mut out, text, i64::from(x), i64::from(y));
    out
}

/// Values for the placeholders of a text.
#[derive(Clone, Default, Debug)]
pub struct Placeholders {
    pub file: String,
    pub folder: String,
    pub width: u32,
    pub height: u32,
    pub taken: String,
}

/// `text` with `$F` (file name), `$P` (folder), `$W`/`$H` (size), `$E` (date taken), `$D`
/// (today), `$T` (time now) replaced; `$$` writes a dollar sign.
pub fn expand(text: &str, values: &Placeholders) -> String {
    let now = chrono::Local::now();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('F') => out.push_str(&values.file),
            Some('P') => out.push_str(&values.folder),
            Some('W') => out.push_str(&values.width.to_string()),
            Some('H') => out.push_str(&values.height.to_string()),
            Some('E') => out.push_str(&values.taken),
            Some('D') => out.push_str(&now.format("%Y-%m-%d").to_string()),
            Some('T') => out.push_str(&now.format("%H:%M").to_string()),
            Some('$') => out.push('$'),
            _ => {
                out.push('$');
                continue;
            }
        }
        chars.next();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> GrayImage {
        GrayImage::from_fn(20, 10, |x, y| {
            Luma(if (4..16).contains(&x) && (2..8).contains(&y) { [255] } else { [0] })
        })
    }

    #[test]
    fn plain_style_keeps_the_mask_in_the_text_colour() {
        let out = render(&block(), &[], 10.0, [200, 10, 20], &Style::default());
        assert_eq!(out.dimensions(), (20, 10));
        assert_eq!(out.get_pixel(5, 3).0, [200, 10, 20, 255]);
        assert_eq!(out.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn outline_box_and_opacity() {
        let style = Style { outline: 2, outline_color: [0, 0, 255], opacity: 50.0, ..Style::default() };
        let out = render(&block(), &[], 10.0, [255, 0, 0], &style);
        assert_eq!(out.dimensions(), (24, 14));
        assert_eq!(out.get_pixel(5, 5).0, [0, 0, 255, 255], "outline around the text");
        let centre = out.get_pixel(12, 7).0;
        assert_eq!(centre[3], 255);
        assert!(centre[0] > 100 && centre[2] > 100, "half-transparent text over the outline: {centre:?}");
        let boxed = render(
            &block(),
            &[],
            10.0,
            [0; 3],
            &Style { background: Background::Box, background_color: [9, 9, 9], ..Style::default() },
        );
        assert_eq!(boxed.get_pixel(0, 0).0, [9, 9, 9, 255]);
    }

    #[test]
    fn underline_and_bold_add_coverage() {
        let line = Line { left: 2.0, right: 18.0, baseline: 6.0 };
        let plain = render(&GrayImage::new(20, 10), &[line], 10.0, [1, 2, 3], &Style::default());
        assert!(plain.pixels().all(|p| p[3] == 0));
        let underlined = render(
            &GrayImage::new(20, 10),
            &[line],
            10.0,
            [1, 2, 3],
            &Style { underline: true, ..Style::default() },
        );
        assert_eq!(underlined.get_pixel(10, 7)[3], 255);
        let count = |image: &RgbaImage| image.pixels().filter(|p| p[3] > 0).count();
        let bold = render(&block(), &[], 30.0, [0; 3], &Style { bold: true, ..Style::default() });
        assert!(count(&bold) > count(&render(&block(), &[], 30.0, [0; 3], &Style::default())));
    }

    #[test]
    fn bubble_and_rotation_grow_the_raster() {
        let bubble = render(
            &block(),
            &[],
            10.0,
            [0; 3],
            &Style { background: Background::Bubble, ..Style::default() },
        );
        assert!(bubble.width() > 20 && bubble.height() > 10);
        assert_eq!(bubble.get_pixel(bubble.width() / 2, bubble.height() / 3)[3], 255);
        let turned = render(&block(), &[], 10.0, [0; 3], &Style { rotation: 90.0, ..Style::default() });
        assert_eq!(turned.dimensions(), (10, 20));
    }

    #[test]
    fn captions_add_a_band() {
        let image = RgbaImage::from_pixel(40, 20, Rgba([1, 2, 3, 255]));
        let text = RgbaImage::from_pixel(10, 5, Rgba([200, 0, 0, 255]));
        let style = Style { background_color: [250, 250, 250], align: Align::Center, ..Style::default() };
        let below = caption(&image, &text, false, &style, 10.0);
        assert_eq!(below.dimensions(), (40, 33));
        assert_eq!(below.get_pixel(0, 0).0, [1, 2, 3, 255]);
        assert_eq!(below.get_pixel(0, 25).0, [250, 250, 250, 255]);
        assert_eq!(below.get_pixel(20, 26).0, [200, 0, 0, 255]);
        let above = caption(&image, &text, true, &style, 10.0);
        assert_eq!(above.get_pixel(0, 32).0, [1, 2, 3, 255]);
        assert_eq!(above.get_pixel(20, 6).0, [200, 0, 0, 255]);
    }

    #[test]
    fn placeholders_expand() {
        let values = Placeholders {
            file: "a.jpg".into(),
            folder: "/p".into(),
            width: 4,
            height: 3,
            taken: "2024".into(),
        };
        assert_eq!(expand("$F in $P: $Wx$H, $E, $$5, $Q", &values), "a.jpg in /p: 4x3, 2024, $5, $Q");
        assert_eq!(expand("$D", &values).len(), 10);
    }
}
