//! Geometric operations: free rotation, skew, tiling, frames, rounded corners, shape masks and
//! drop shadows. Pure functions on [`RgbaImage`]; resampling is bilinear.

use crate::filters::{banded, blur};
use crate::model::Crop;
use image::{Rgba, RgbaImage};

/// The colour at the real position (x, y) by bilinear interpolation, or `None` outside the image.
fn sample(image: &RgbaImage, x: f32, y: f32, smooth: bool) -> Option<[u8; 4]> {
    let (w, h) = (image.width() as f32, image.height() as f32);
    if x < -0.5 || y < -0.5 || x > w - 0.5 || y > h - 0.5 {
        return None;
    }
    if !smooth {
        let (px, py) = (x.round().clamp(0.0, w - 1.0) as u32, y.round().clamp(0.0, h - 1.0) as u32);
        return Some(image.get_pixel(px, py).0);
    }
    let (x, y) = (x.clamp(0.0, w - 1.0), y.clamp(0.0, h - 1.0));
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(image.width() - 1), (y0 + 1).min(image.height() - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let p = |px, py| image.get_pixel(px, py).0.map(f32::from);
    let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
    Some(std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8
    }))
}

/// How a free rotation treats the corners.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rotation {
    /// Clockwise angle in degrees.
    pub degrees: f32,
    /// Keep the original size (corners are cut) instead of growing the canvas.
    pub keep_size: bool,
    /// Bilinear resampling; without it, nearest neighbour.
    pub smooth: bool,
    pub background: [u8; 4],
}

/// The image rotated clockwise by `rotation.degrees`, uncovered areas in its background colour.
pub fn rotate(image: &RgbaImage, rotation: Rotation) -> RgbaImage {
    let (w, h) = (image.width() as f32, image.height() as f32);
    let radians = rotation.degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let (out_w, out_h) = if rotation.keep_size {
        (image.width(), image.height())
    } else {
        (
            (w * cos.abs() + h * sin.abs()).round().max(1.0) as u32,
            (w * sin.abs() + h * cos.abs()).round().max(1.0) as u32,
        )
    };
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (ox, oy) = (out_w as f32 / 2.0, out_h as f32 / 2.0);
    banded(out_w, out_h, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - ox, y as f32 + 0.5 - oy);
        let sx = cos * dx + sin * dy + cx - 0.5;
        let sy = -sin * dx + cos * dy + cy - 0.5;
        sample(image, sx, sy, rotation.smooth).unwrap_or(rotation.background)
    })
}

/// The clockwise rotation that makes the line from `a` to `b` horizontal or vertical, whichever
/// it is closer to.
pub fn straighten_angle(a: (f32, f32), b: (f32, f32)) -> f32 {
    let angle = (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
    // The line's deviation from the nearest multiple of 90°.
    let deviation = angle - (angle / 90.0).round() * 90.0;
    -deviation
}

/// The image sheared horizontally by `x_degrees` (lower rows move right) and then vertically
/// by `y_degrees` (right columns move down); the canvas grows to hold it.
pub fn skew(image: &RgbaImage, x_degrees: f32, y_degrees: f32, background: [u8; 4]) -> RgbaImage {
    let (w, h) = (image.width() as f32, image.height() as f32);
    let (kx, ky) = (x_degrees.to_radians().tan(), y_degrees.to_radians().tan());
    let out_w = (w + (h * kx).abs()).round().max(1.0);
    let out_h = (h + (out_w * ky).abs()).round().max(1.0);
    let shift_x = if kx < 0.0 { -h * kx } else { 0.0 };
    let shift_y = if ky < 0.0 { -out_w * ky } else { 0.0 };
    banded(out_w as u32, out_h as u32, |x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let sheared_y = py - shift_y - ky * px;
        let sheared_x = px - shift_x - kx * sheared_y;
        sample(image, sheared_x - 0.5, sheared_y - 0.5, true).unwrap_or(background)
    })
}

/// `columns`×`rows` copies of the image with `spacing` pixels of `background` between them.
pub fn tile(image: &RgbaImage, columns: u32, rows: u32, spacing: u32, background: [u8; 4]) -> RgbaImage {
    let (w, h) = image.dimensions();
    let (columns, rows) = (columns.max(1), rows.max(1));
    let out_w = columns * w + (columns - 1) * spacing;
    let out_h = rows * h + (rows - 1) * spacing;
    let (step_x, step_y) = (w + spacing, h + spacing);
    banded(out_w, out_h, |x, y| {
        let (ix, iy) = (x % step_x, y % step_y);
        if ix < w && iy < h {
            image.get_pixel(ix, iy).0
        } else {
            background
        }
    })
}

/// The rectangles of a `columns`×`rows` split of a `w`×`h` image, row by row; each tile reaches
/// `overlap` pixels into its neighbours.
pub fn tiles(w: u32, h: u32, columns: u32, rows: u32, overlap: u32) -> Vec<Crop> {
    let (columns, rows) = (columns.clamp(1, w.max(1)), rows.clamp(1, h.max(1)));
    let edge = |i: u32, n: u32, size: u32| (u64::from(i) * u64::from(size) / u64::from(n)) as u32;
    let mut result = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let left = edge(column, columns, w).saturating_sub(overlap);
            let top = edge(row, rows, h).saturating_sub(overlap);
            let right = (edge(column + 1, columns, w) + overlap).min(w);
            let bottom = (edge(row + 1, rows, h) + overlap).min(h);
            result.push(Crop { x: left, y: top, w: right - left, h: bottom - top });
        }
    }
    result
}

/// The look of one layer of a frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameStyle {
    Flat,
    /// Lighter on the top and left, darker on the bottom and right.
    Raised,
    /// Darker on the top and left, lighter on the bottom and right.
    Sunken,
}

/// One layer of a frame, counted from the image outwards.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FrameLayer {
    pub width: u32,
    pub color: [u8; 4],
    pub style: FrameStyle,
}

/// The image surrounded by the frame layers, the first one next to the image.
pub fn frame(image: &RgbaImage, layers: &[FrameLayer]) -> RgbaImage {
    let total: u32 = layers.iter().map(|layer| layer.width).sum();
    let (w, h) = image.dimensions();
    let (out_w, out_h) = (w + 2 * total, h + 2 * total);
    banded(out_w, out_h, |x, y| {
        let distance_left = x.min(y).min(out_w - 1 - x).min(out_h - 1 - y);
        if distance_left >= total {
            return image.get_pixel(x - total, y - total).0;
        }
        // Which layer the pixel belongs to, from the outside in.
        let mut edge = 0;
        for layer in layers.iter().rev() {
            if distance_left < edge + layer.width {
                let light_side = x.min(y) <= (out_w - 1 - x).min(out_h - 1 - y);
                let shade = match (layer.style, light_side) {
                    (FrameStyle::Flat, _) => 1.0,
                    (FrameStyle::Raised, true) | (FrameStyle::Sunken, false) => 1.35,
                    _ => 0.6,
                };
                let [r, g, b, a] = layer.color;
                let lit = |v: u8| (f32::from(v) * shade).round().clamp(0.0, 255.0) as u8;
                return [lit(r), lit(g), lit(b), a];
            }
            edge += layer.width;
        }
        [0; 4]
    })
}

/// Shapes that Shape mask cuts the image to; everything outside becomes transparent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaskShape {
    RoundedCorners,
    Circle,
    Ellipse,
    Hexagon,
    Star,
    Heart,
}

/// Whether the point (u, v), both in −1..1 across the image, lies inside `shape`.
fn inside_shape(shape: MaskShape, u: f32, v: f32, aspect: f32, radius: f32) -> bool {
    match shape {
        MaskShape::RoundedCorners => {
            // `radius` is a fraction of the shorter side; (u, v) are scaled per axis.
            let (rx, ry) = if aspect >= 1.0 { (radius / aspect, radius) } else { (radius, radius * aspect) };
            let qx = (u.abs() - (1.0 - 2.0 * rx)).max(0.0) / (2.0 * rx).max(1e-6);
            let qy = (v.abs() - (1.0 - 2.0 * ry)).max(0.0) / (2.0 * ry).max(1e-6);
            qx * qx + qy * qy <= 1.0
        }
        MaskShape::Ellipse => u * u + v * v <= 1.0,
        MaskShape::Circle => {
            let (u, v) = if aspect >= 1.0 { (u * aspect, v) } else { (u, v / aspect) };
            u * u + v * v <= 1.0
        }
        MaskShape::Hexagon => {
            let (u, v) = (u.abs(), v.abs());
            v <= 0.866 && 0.866 * u + 0.5 * v <= 0.866
        }
        MaskShape::Star => {
            let angle = v.atan2(u) + std::f32::consts::FRAC_PI_2;
            let r = (u * u + v * v).sqrt();
            let sector = (angle.rem_euclid(std::f32::consts::TAU / 5.0)) / (std::f32::consts::TAU / 5.0);
            // Radius of the star's edge along this direction: 1 at the tips, 0.42 between them.
            let t = (sector - 0.5).abs() * 2.0;
            r <= 0.42 + (1.0 - 0.42) * t.powf(1.6)
        }
        MaskShape::Heart => {
            let (x, y) = (u * 1.2, -v * 1.2 + 0.25);
            let a = x * x + y * y - 1.0;
            a * a * a - x * x * y * y * y <= 0.0
        }
    }
}

/// The image cut to `shape`, outside transparent; `radius` (0–0.5 of the shorter side) applies
/// to rounded corners.
pub fn mask(image: &RgbaImage, shape: MaskShape, radius: f32) -> RgbaImage {
    let (w, h) = image.dimensions();
    let aspect = w as f32 / h.max(1) as f32;
    banded(w, h, |x, y| {
        let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
        let v = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
        let mut p = image.get_pixel(x, y).0;
        if !inside_shape(shape, u, v, aspect, radius.clamp(0.0, 0.5)) {
            p[3] = 0;
        }
        p
    })
}

/// A drop shadow behind the image: the canvas grows by the offset plus the blur, the shadow is
/// the image's silhouette in `color`, softened by `blur` and moved by `offset`.
pub fn drop_shadow(
    image: &RgbaImage,
    offset: (i32, i32),
    softness: f32,
    color: [u8; 4],
    background: [u8; 4],
) -> RgbaImage {
    let margin = (softness * 2.0).ceil() as i32;
    let (w, h) = (image.width() as i32, image.height() as i32);
    let left = margin + (-offset.0).max(0);
    let top = margin + (-offset.1).max(0);
    let out_w = (w + 2 * margin + offset.0.abs()) as u32;
    let out_h = (h + 2 * margin + offset.1.abs()) as u32;
    let mut silhouette = RgbaImage::new(out_w, out_h);
    for (x, y, p) in image.enumerate_pixels() {
        let (sx, sy) = (x as i32 + left + offset.0, y as i32 + top + offset.1);
        let alpha = (u32::from(p[3]) * u32::from(color[3]) / 255) as u8;
        silhouette.put_pixel(sx as u32, sy as u32, Rgba([color[0], color[1], color[2], alpha]));
    }
    let shadow = blur(&silhouette, softness);
    let over = |under: [u8; 4], top: [u8; 4]| -> [u8; 4] {
        let ta = f32::from(top[3]) / 255.0;
        let ua = f32::from(under[3]) / 255.0;
        let a = ta + ua * (1.0 - ta);
        if a <= 0.0 {
            return [0; 4];
        }
        let mix = |t: u8, u: u8| ((f32::from(t) * ta + f32::from(u) * ua * (1.0 - ta)) / a).round() as u8;
        [mix(top[0], under[0]), mix(top[1], under[1]), mix(top[2], under[2]), (a * 255.0).round() as u8]
    };
    banded(out_w, out_h, |x, y| {
        let mut p = over(background, shadow.get_pixel(x, y).0);
        let (ix, iy) = (x as i32 - left, y as i32 - top);
        if (0..w).contains(&ix) && (0..h).contains(&iy) {
            p = over(p, image.get_pixel(ix as u32, iy as u32).0);
        }
        p
    })
}

/// `base` with `mark` scaled to `scale` percent drawn over it at `opacity` percent, in the
/// corner, edge or centre that `anchor` (column and row, 0–2) names, `offset` pixels inwards.
pub fn watermark(
    base: &RgbaImage,
    mark: &RgbaImage,
    anchor: [u32; 2],
    offset: (u32, u32),
    scale: f32,
    opacity: f32,
) -> RgbaImage {
    let (w, h) = (
        ((mark.width() as f32 * scale / 100.0).round() as u32).max(1),
        ((mark.height() as f32 * scale / 100.0).round() as u32).max(1),
    );
    let mut mark = if (w, h) == mark.dimensions() {
        mark.clone()
    } else {
        image::imageops::resize(mark, w, h, image::imageops::FilterType::Lanczos3)
    };
    for p in mark.pixels_mut() {
        p[3] = (f32::from(p[3]) * opacity.clamp(0.0, 100.0) / 100.0).round() as u8;
    }
    let place = |anchor: u32, space: u32, size: u32, inset: u32| -> i64 {
        match anchor {
            0 => i64::from(inset),
            1 => (i64::from(space) - i64::from(size)) / 2,
            _ => i64::from(space) - i64::from(size) - i64::from(inset),
        }
    };
    let mut result = base.clone();
    let x = place(anchor[0], base.width(), w, offset.0);
    let y = place(anchor[1], base.height(), h, offset.1);
    image::imageops::overlay(&mut result, &mark, x, y);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 10) as u8, (y * 10) as u8, 7, 255]))
    }

    #[test]
    fn watermark_goes_to_its_corner_with_opacity() {
        let base = RgbaImage::from_pixel(20, 10, Rgba([0, 0, 0, 255]));
        let mark = RgbaImage::from_pixel(4, 2, Rgba([255, 255, 255, 255]));
        let marked = watermark(&base, &mark, [2, 2], (1, 1), 100.0, 50.0);
        assert_eq!(marked.get_pixel(18, 8).0[..3], [128, 128, 128]);
        assert_eq!(marked.get_pixel(15, 7).0[..3], [128, 128, 128]);
        assert_eq!(marked.get_pixel(14, 7).0, [0, 0, 0, 255]);
        assert_eq!(marked.get_pixel(19, 9).0, [0, 0, 0, 255]);
        let centred = watermark(&base, &mark, [1, 1], (0, 0), 200.0, 100.0);
        assert_eq!(centred.get_pixel(6, 3).0, [255, 255, 255, 255]);
        assert_eq!(centred.get_pixel(5, 3).0, [0, 0, 0, 255]);
    }

    #[test]
    fn quarter_turns_move_pixels_exactly() {
        let image = numbered(4, 2);
        let turned =
            rotate(&image, Rotation { degrees: 90.0, keep_size: false, smooth: false, background: [0; 4] });
        assert_eq!(turned.dimensions(), (2, 4));
        assert_eq!(turned.get_pixel(1, 0), image.get_pixel(0, 0));
        assert_eq!(turned.get_pixel(0, 3), image.get_pixel(3, 1));
        let same =
            rotate(&image, Rotation { degrees: 0.0, keep_size: true, smooth: true, background: [0; 4] });
        assert_eq!(same, image);
    }

    #[test]
    fn free_rotation_grows_the_canvas_and_fills_corners() {
        let image = RgbaImage::from_pixel(100, 50, Rgba([200, 100, 50, 255]));
        let rotation = Rotation { degrees: 30.0, keep_size: false, smooth: true, background: [1, 2, 3, 4] };
        let turned = rotate(&image, rotation);
        assert_eq!(turned.dimensions(), (112, 93));
        assert_eq!(turned.get_pixel(0, 0).0, [1, 2, 3, 4]);
        assert_eq!(turned.get_pixel(56, 46).0, [200, 100, 50, 255]);
        let kept = rotate(&image, Rotation { keep_size: true, ..rotation });
        assert_eq!(kept.dimensions(), (100, 50));
    }

    #[test]
    fn straighten_levels_the_nearest_axis() {
        assert!((straighten_angle((0.0, 0.0), (100.0, 5.0)) + 2.862).abs() < 0.01);
        assert!((straighten_angle((0.0, 0.0), (-100.0, 5.0)) - 2.862).abs() < 0.01);
        assert!((straighten_angle((0.0, 0.0), (3.0, 100.0)) - 1.718).abs() < 0.01);
        assert_eq!(straighten_angle((0.0, 0.0), (10.0, 0.0)), 0.0);
    }

    #[test]
    fn skew_grows_by_the_shear() {
        let image = RgbaImage::from_pixel(10, 10, Rgba([9, 9, 9, 255]));
        let sheared = skew(&image, 45.0, 0.0, [0; 4]);
        assert_eq!(sheared.dimensions(), (20, 10));
        assert_eq!(sheared.get_pixel(0, 0).0, [9, 9, 9, 255]);
        assert_eq!(sheared.get_pixel(0, 9).0, [0; 4]);
        assert_eq!(sheared.get_pixel(19, 9).0, [9, 9, 9, 255]);
        assert_eq!(sheared.get_pixel(19, 0).0, [0; 4]);
        assert_eq!(skew(&image, 0.0, 0.0, [0; 4]), image);
    }

    #[test]
    fn tile_repeats_with_spacing() {
        let image = numbered(2, 2);
        let tiled = tile(&image, 3, 2, 1, [5, 5, 5, 255]);
        assert_eq!(tiled.dimensions(), (8, 5));
        assert_eq!(tiled.get_pixel(3, 0), image.get_pixel(0, 0));
        assert_eq!(tiled.get_pixel(2, 0).0, [5, 5, 5, 255]);
        assert_eq!(tiled.get_pixel(7, 4), image.get_pixel(1, 1));
    }

    #[test]
    fn tiles_cover_the_image_with_overlap() {
        let split = tiles(10, 6, 3, 2, 0);
        assert_eq!(split.len(), 6);
        assert_eq!(split[0], Crop { x: 0, y: 0, w: 3, h: 3 });
        assert_eq!(split[5], Crop { x: 6, y: 3, w: 4, h: 3 });
        assert_eq!(split.iter().map(|c| u64::from(c.w * c.h)).sum::<u64>(), 60);
        let overlapping = tiles(10, 6, 2, 1, 2);
        assert_eq!(overlapping[0], Crop { x: 0, y: 0, w: 7, h: 6 });
        assert_eq!(overlapping[1], Crop { x: 3, y: 0, w: 7, h: 6 });
    }

    #[test]
    fn frame_layers_surround_the_image() {
        let image = numbered(3, 3);
        let layers = [
            FrameLayer { width: 1, color: [100, 100, 100, 255], style: FrameStyle::Flat },
            FrameLayer { width: 2, color: [100, 0, 0, 255], style: FrameStyle::Raised },
        ];
        let framed = frame(&image, &layers);
        assert_eq!(framed.dimensions(), (9, 9));
        assert_eq!(framed.get_pixel(3, 3), image.get_pixel(0, 0));
        assert_eq!(framed.get_pixel(2, 4).0, [100, 100, 100, 255]);
        assert_eq!(framed.get_pixel(0, 4).0, [135, 0, 0, 255]);
        assert_eq!(framed.get_pixel(8, 4).0, [60, 0, 0, 255]);
    }

    #[test]
    fn masks_clear_the_outside() {
        let image = RgbaImage::from_pixel(40, 40, Rgba([10, 20, 30, 255]));
        for shape in
            [MaskShape::Circle, MaskShape::Ellipse, MaskShape::Hexagon, MaskShape::Star, MaskShape::Heart]
        {
            let cut = mask(&image, shape, 0.2);
            assert_eq!(cut.get_pixel(0, 0)[3], 0, "{shape:?} corner");
            assert_eq!(cut.get_pixel(20, 22)[3], 255, "{shape:?} centre");
        }
        let rounded = mask(&image, MaskShape::RoundedCorners, 0.25);
        assert_eq!(rounded.get_pixel(0, 0)[3], 0);
        assert_eq!(rounded.get_pixel(20, 0)[3], 255);
        assert_eq!(rounded.get_pixel(0, 20)[3], 255);
    }

    #[test]
    fn shadow_grows_the_canvas_and_keeps_the_image_on_top() {
        let image = RgbaImage::from_pixel(10, 10, Rgba([200, 0, 0, 255]));
        let shadowed = drop_shadow(&image, (4, 4), 2.0, [0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!(shadowed.dimensions(), (22, 22));
        assert_eq!(shadowed.get_pixel(4, 4).0, [200, 0, 0, 255]);
        assert!(shadowed.get_pixel(15, 15)[0] < 128, "shadow below and right");
        assert_eq!(shadowed.get_pixel(0, 21).0, [255, 255, 255, 255]);
    }
}
