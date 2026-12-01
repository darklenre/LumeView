//! Pixel operations on a selection: its shape and inversion, cut and fill, strips, automatic
//! border cropping and pasting into or beside the image. Pure functions on [`RgbaImage`].

use crate::model::Crop;
use image::{Rgba, RgbaImage};

/// The shape inscribed in the selection rectangle.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    #[default]
    Rectangle,
    Ellipse,
}

/// The guide lines drawn inside the selection.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Grid {
    None,
    #[default]
    Thirds,
    Quarters,
    GoldenSection,
}

impl Grid {
    /// Positions of the guide lines as fractions of the selection's width and height.
    pub fn fractions(self) -> &'static [f32] {
        const GOLDEN: f32 = 0.381_966;
        match self {
            Grid::None => &[],
            Grid::Thirds => &[1.0 / 3.0, 2.0 / 3.0],
            Grid::Quarters => &[0.25, 0.5, 0.75],
            Grid::GoldenSection => &[GOLDEN, 1.0 - GOLDEN],
        }
    }
}

/// The part of the image an operation affects: the selection's shape, or everything outside it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub crop: Crop,
    pub shape: Shape,
    pub inverted: bool,
}

impl Area {
    /// Whether the pixel (x, y) belongs to the area.
    pub fn contains(&self, x: u32, y: u32) -> bool {
        let c = self.crop;
        let in_rect = x >= c.x && y >= c.y && x < c.x + c.w && y < c.y + c.h;
        let inside = in_rect
            && match self.shape {
                Shape::Rectangle => true,
                Shape::Ellipse => {
                    let (rx, ry) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
                    let dx = (x as f32 + 0.5 - c.x as f32 - rx) / rx;
                    let dy = (y as f32 + 0.5 - c.y as f32 - ry) / ry;
                    dx * dx + dy * dy <= 1.0
                }
            };
        inside != self.inverted
    }
    /// Whether every pixel of the selection rectangle belongs to the area and nothing outside it.
    pub fn is_plain_rectangle(&self) -> bool {
        self.shape == Shape::Rectangle && !self.inverted
    }
}

/// `edited` where `area` contains the pixel, `original` elsewhere.
pub fn blend(original: &RgbaImage, edited: &RgbaImage, area: Area) -> RgbaImage {
    RgbaImage::from_fn(original.width(), original.height(), |x, y| {
        if area.contains(x, y) {
            *edited.get_pixel(x, y)
        } else {
            *original.get_pixel(x, y)
        }
    })
}

/// The image with every pixel of `area` set to `color`.
pub fn fill(image: &RgbaImage, area: Area, color: Rgba<u8>) -> RgbaImage {
    let mut result = image.clone();
    for (x, y, pixel) in result.enumerate_pixels_mut() {
        if area.contains(x, y) {
            *pixel = color;
        }
    }
    result
}

/// The selection rectangle cut out of the image; pixels outside an elliptical shape become
/// transparent.
pub fn cut_out(image: &RgbaImage, crop: Crop, shape: Shape) -> RgbaImage {
    let mut part = image::imageops::crop_imm(image, crop.x, crop.y, crop.w, crop.h).to_image();
    if shape != Shape::Rectangle {
        let local = Area { crop: Crop { x: 0, y: 0, ..crop }, shape, inverted: false };
        for (x, y, pixel) in part.enumerate_pixels_mut() {
            if !local.contains(x, y) {
                pixel[3] = 0;
            }
        }
    }
    part
}

/// The image without the rows (`vertical` false) or columns (`vertical` true) that `crop` spans.
pub fn remove_strip(image: &RgbaImage, crop: Crop, vertical: bool) -> RgbaImage {
    let (w, h) = image.dimensions();
    if vertical {
        let removed = crop.w.min(w - 1);
        RgbaImage::from_fn(w - removed, h, |x, y| {
            *image.get_pixel(if x < crop.x { x } else { x + removed }, y)
        })
    } else {
        let removed = crop.h.min(h - 1);
        RgbaImage::from_fn(w, h - removed, |x, y| {
            *image.get_pixel(x, if y < crop.y { y } else { y + removed })
        })
    }
}

/// The image with a strip of `color` as wide or tall as `crop` inserted at its position: columns
/// when `vertical`, rows otherwise.
pub fn insert_strip(image: &RgbaImage, crop: Crop, vertical: bool, color: Rgba<u8>) -> RgbaImage {
    let (w, h) = image.dimensions();
    if vertical {
        RgbaImage::from_fn(w + crop.w, h, |x, y| match x {
            x if x < crop.x => *image.get_pixel(x, y),
            x if x < crop.x + crop.w => color,
            x => *image.get_pixel(x - crop.w, y),
        })
    } else {
        RgbaImage::from_fn(w, h + crop.h, |x, y| match y {
            y if y < crop.y => *image.get_pixel(x, y),
            y if y < crop.y + crop.h => color,
            y => *image.get_pixel(x, y - crop.h),
        })
    }
}

/// The rectangle inside the uniform border of the image: rows and columns whose every pixel lies
/// within `tolerance` of the top-left pixel are trimmed. `None` when nothing would remain or
/// there is no border.
pub fn auto_crop(image: &RgbaImage, tolerance: u8) -> Option<Crop> {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let border = image.get_pixel(0, 0).0;
    let plain = |p: &Rgba<u8>| p.0.iter().zip(border).all(|(a, b)| a.abs_diff(b) <= tolerance);
    let row_plain = |y: u32| (0..w).all(|x| plain(image.get_pixel(x, y)));
    let column_plain = |x: u32, top: u32, bottom: u32| (top..bottom).all(|y| plain(image.get_pixel(x, y)));
    let top = (0..h).find(|&y| !row_plain(y))?;
    let bottom = (top..h).rev().find(|&y| !row_plain(y))? + 1;
    let left = (0..w).find(|&x| !column_plain(x, top, bottom))?;
    let right = (left..w).rev().find(|&x| !column_plain(x, top, bottom))? + 1;
    let crop = Crop { x: left, y: top, w: right - left, h: bottom - top };
    (crop != Crop { x: 0, y: 0, w, h }).then_some(crop)
}

/// The largest rectangle with the selection's aspect ratio that fits in a `w`×`h` image,
/// centred.
pub fn maximize(crop: Crop, w: u32, h: u32) -> Crop {
    let ratio = crop.w.max(1) as f64 / crop.h.max(1) as f64;
    let (mut cw, mut ch) = (w as f64, w as f64 / ratio);
    if ch > h as f64 {
        ch = h as f64;
        cw = h as f64 * ratio;
    }
    let (cw, ch) = ((cw.round() as u32).clamp(1, w), (ch.round() as u32).clamp(1, h));
    Crop { x: (w - cw) / 2, y: (h - ch) / 2, w: cw, h: ch }
}

/// `pasted` stretched to fill the selection rectangle of `image`.
pub fn paste_into(image: &RgbaImage, pasted: &RgbaImage, crop: Crop) -> RgbaImage {
    let resized = image::imageops::resize(pasted, crop.w, crop.h, image::imageops::FilterType::Lanczos3);
    let mut result = image.clone();
    image::imageops::overlay(&mut result, &resized, i64::from(crop.x), i64::from(crop.y));
    result
}

/// The side of the image where Paste special places the clipboard image.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// `image` and `pasted` side by side on one canvas, aligned to the top or left edge; the space
/// that neither covers is `background`.
pub fn paste_beside(image: &RgbaImage, pasted: &RgbaImage, side: Side, background: Rgba<u8>) -> RgbaImage {
    let (iw, ih) = image.dimensions();
    let (pw, ph) = pasted.dimensions();
    let horizontal = matches!(side, Side::Left | Side::Right);
    let (w, h) = if horizontal { (iw + pw, ih.max(ph)) } else { (iw.max(pw), ih + ph) };
    let (image_at, pasted_at) = match side {
        Side::Left => ((pw, 0), (0, 0)),
        Side::Right => ((0, 0), (iw, 0)),
        Side::Top => ((0, ph), (0, 0)),
        Side::Bottom => ((0, 0), (0, ih)),
    };
    let mut result = RgbaImage::from_pixel(w, h, background);
    image::imageops::replace(&mut result, image, i64::from(image_at.0), i64::from(image_at.1));
    image::imageops::replace(&mut result, pasted, i64::from(pasted_at.0), i64::from(pasted_at.1));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, 0, 255]))
    }

    #[test]
    fn ellipse_and_inverted_areas() {
        let crop = Crop { x: 0, y: 0, w: 10, h: 10 };
        let ellipse = Area { crop, shape: Shape::Ellipse, inverted: false };
        assert!(ellipse.contains(5, 5));
        assert!(!ellipse.contains(0, 0));
        assert!(!ellipse.contains(12, 5));
        let outside = Area { inverted: true, ..ellipse };
        assert!(outside.contains(0, 0));
        assert!(outside.contains(12, 5));
        assert!(!outside.contains(5, 5));
    }

    #[test]
    fn fill_and_cut_out_follow_the_shape() {
        let image = numbered(10, 10);
        let area = Area { crop: Crop { x: 0, y: 0, w: 10, h: 10 }, shape: Shape::Ellipse, inverted: false };
        let filled = fill(&image, area, Rgba([9, 9, 9, 9]));
        assert_eq!(filled.get_pixel(5, 5).0, [9, 9, 9, 9]);
        assert_eq!(filled.get_pixel(0, 0), image.get_pixel(0, 0));
        let part = cut_out(&image, Crop { x: 2, y: 2, w: 6, h: 6 }, Shape::Ellipse);
        assert_eq!(part.dimensions(), (6, 6));
        assert_eq!(part.get_pixel(0, 0)[3], 0);
        assert_eq!(part.get_pixel(3, 3).0, [5, 5, 0, 255]);
    }

    #[test]
    fn strips_are_removed_and_inserted() {
        let image = numbered(6, 4);
        let crop = Crop { x: 2, y: 1, w: 2, h: 2 };
        let narrower = remove_strip(&image, crop, true);
        assert_eq!(narrower.dimensions(), (4, 4));
        assert_eq!(narrower.get_pixel(2, 0).0[0], 4);
        let shorter = remove_strip(&image, crop, false);
        assert_eq!(shorter.dimensions(), (6, 2));
        assert_eq!(shorter.get_pixel(0, 1).0[1], 3);
        let red = Rgba([255, 0, 0, 255]);
        let wider = insert_strip(&image, crop, true, red);
        assert_eq!(wider.dimensions(), (8, 4));
        assert_eq!(*wider.get_pixel(3, 0), red);
        assert_eq!(wider.get_pixel(4, 0).0[0], 2);
        assert_eq!(remove_strip(&wider, crop, true), image);
        assert_eq!(remove_strip(&insert_strip(&image, crop, false, red), crop, false), image);
    }

    #[test]
    fn auto_crop_trims_a_uniform_border() {
        let mut image = RgbaImage::from_pixel(10, 8, Rgba([250, 250, 250, 255]));
        for (x, y) in [(3, 2), (6, 5)] {
            image.put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        assert_eq!(auto_crop(&image, 10), Some(Crop { x: 3, y: 2, w: 4, h: 4 }));
        image.put_pixel(9, 7, Rgba([245, 245, 245, 255]));
        assert_eq!(auto_crop(&image, 10), Some(Crop { x: 3, y: 2, w: 4, h: 4 }));
        assert_eq!(auto_crop(&image, 2), Some(Crop { x: 3, y: 2, w: 7, h: 6 }));
        assert_eq!(auto_crop(&RgbaImage::from_pixel(4, 4, Rgba([1; 4])), 0), None);
        assert_eq!(auto_crop(&numbered(4, 4), 0), None);
    }

    #[test]
    fn maximize_keeps_the_ratio_and_centers() {
        assert_eq!(
            maximize(Crop { x: 5, y: 5, w: 20, h: 10 }, 100, 100),
            Crop { x: 0, y: 25, w: 100, h: 50 }
        );
        assert_eq!(
            maximize(Crop { x: 0, y: 0, w: 10, h: 20 }, 100, 100),
            Crop { x: 25, y: 0, w: 50, h: 100 }
        );
    }

    #[test]
    fn paste_beside_grows_the_canvas() {
        let image = RgbaImage::from_pixel(4, 2, Rgba([1, 1, 1, 255]));
        let pasted = RgbaImage::from_pixel(2, 3, Rgba([2, 2, 2, 255]));
        let white = Rgba([255; 4]);
        let left = paste_beside(&image, &pasted, Side::Left, white);
        assert_eq!(left.dimensions(), (6, 3));
        assert_eq!(left.get_pixel(0, 2).0[0], 2);
        assert_eq!(left.get_pixel(2, 0).0[0], 1);
        assert_eq!(*left.get_pixel(2, 2), white);
        let below = paste_beside(&image, &pasted, Side::Bottom, white);
        assert_eq!(below.dimensions(), (4, 5));
        assert_eq!(below.get_pixel(1, 4).0[0], 2);
        assert_eq!(*below.get_pixel(3, 4), white);
    }

    #[test]
    fn paste_into_fills_the_selection() {
        let image = RgbaImage::from_pixel(6, 6, Rgba([0, 0, 0, 255]));
        let pasted = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 50, 255]));
        let result = paste_into(&image, &pasted, Crop { x: 1, y: 2, w: 3, h: 2 });
        assert_eq!(result.get_pixel(1, 2).0, [200, 100, 50, 255]);
        assert_eq!(result.get_pixel(3, 3).0, [200, 100, 50, 255]);
        assert_eq!(result.get_pixel(4, 3).0, [0, 0, 0, 255]);
    }

    #[test]
    fn grid_fractions() {
        assert!(Grid::None.fractions().is_empty());
        assert_eq!(Grid::Quarters.fractions(), &[0.25, 0.5, 0.75]);
        assert!((Grid::GoldenSection.fractions()[1] - 0.618).abs() < 0.001);
    }
}
