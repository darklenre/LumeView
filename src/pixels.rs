//! Whole-image pixel passes, split into bands of rows that run on every core. Each pass over a
//! 12–24 MP photo would otherwise keep it off the screen for tens of milliseconds.
use eframe::egui;
use image::{metadata::Orientation, DynamicImage, RgbaImage};
use std::ops::Range;

/// Below this many bytes of output a pass runs on the calling thread. Tests split every image,
/// so that the banded path is the one they check.
const PARALLEL_FROM: usize = if cfg!(test) { 1 } else { 4 << 20 };

/// Runs `pass` on bands of whole rows of `out`, each row `row_len` items long, and returns the
/// result of every band in order. `pass` receives the band's row numbers and its items.
pub(crate) fn in_bands<T: Send, R: Send>(
    out: &mut [T],
    row_len: usize,
    pass: impl Fn(Range<usize>, &mut [T]) -> R + Sync,
) -> Vec<R> {
    let rows = out.len().checked_div(row_len).unwrap_or(0);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if rows < 2 || cores == 1 || std::mem::size_of_val(out) < PARALLEL_FROM {
        return vec![pass(0..rows, out)];
    }
    let band_rows = rows.div_ceil(cores);
    std::thread::scope(|scope| {
        let pass = &pass;
        let workers: Vec<_> = out
            .chunks_mut(band_rows * row_len)
            .enumerate()
            .map(|(band, items)| {
                let first = band * band_rows;
                scope.spawn(move || pass(first..first + items.len() / row_len, items))
            })
            .collect();
        workers.into_iter().map(|worker| worker.join().unwrap()).collect()
    })
}

/// The image as 8-bit RGBA; the common 8-bit RGB case is expanded in parallel.
pub fn to_rgba(image: DynamicImage) -> RgbaImage {
    let DynamicImage::ImageRgb8(rgb) = image else {
        return image.into_rgba8();
    };
    let (width, height) = rgb.dimensions();
    let source = rgb.as_raw();
    let row = width as usize;
    let mut out = vec![0; source.len() / 3 * 4];
    in_bands(&mut out, row * 4, |rows, band| {
        for (from, to) in source[rows.start * row * 3..rows.end * row * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .zip(band.as_chunks_mut::<4>().0)
        {
            to[..3].copy_from_slice(from);
            to[3] = 255;
        }
    });
    RgbaImage::from_raw(width, height, out).expect("RGBA buffer matches the image size")
}

/// The image turned upright for an EXIF orientation, with the same result as
/// `DynamicImage::apply_orientation`.
pub fn orient(image: RgbaImage, orientation: Orientation) -> RgbaImage {
    let (width, height) = image.dimensions();
    let (w, h) = (width as usize, height as usize);
    // The source pixel shown at output column x of output row y.
    let source: fn(usize, usize, usize, usize) -> (usize, usize) = match orientation {
        Orientation::NoTransforms => return image,
        Orientation::Rotate90 => |x, y, _, h| (y, h - 1 - x),
        Orientation::Rotate180 => |x, y, w, h| (w - 1 - x, h - 1 - y),
        Orientation::Rotate270 => |x, y, w, _| (w - 1 - y, x),
        Orientation::FlipHorizontal => |x, y, w, _| (w - 1 - x, y),
        Orientation::FlipVertical => |x, y, _, h| (x, h - 1 - y),
        Orientation::Rotate90FlipH => |x, y, _, _| (y, x),
        Orientation::Rotate270FlipH => |x, y, w, h| (w - 1 - y, h - 1 - x),
    };
    let swapped = matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let (out_w, out_h) = if swapped { (height, width) } else { (width, height) };
    let pixels = image.as_raw();
    let mut out = vec![0; pixels.len()];
    in_bands(&mut out, out_w as usize * 4, |rows, band| {
        for (y, row) in rows.zip(band.chunks_exact_mut(out_w as usize * 4)) {
            for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (sx, sy) = source(x, y, w, h);
                let at = (sy * w + sx) * 4;
                to.copy_from_slice(&pixels[at..at + 4]);
            }
        }
    });
    RgbaImage::from_raw(out_w, out_h, out).expect("RGBA buffer matches the image size")
}

/// Applies an 8-bit RGBA color transform to the whole image.
pub fn transform(
    image: &RgbaImage,
    transform: &moxcms::Transform8BitExecutor,
) -> Result<RgbaImage, moxcms::CmsError> {
    let (width, height) = image.dimensions();
    let row = width as usize * 4;
    let source = image.as_raw();
    let mut out = vec![0; source.len()];
    in_bands(&mut out, row, |rows, band| {
        transform.transform(&source[rows.start * row..rows.end * row], band)
    })
    .into_iter()
    .collect::<Result<(), _>>()?;
    Ok(RgbaImage::from_raw(width, height, out).expect("RGBA buffer matches the image size"))
}

/// egui's premultiplied pixels for the image, and whether any pixel is translucent.
pub fn color_image(image: &RgbaImage) -> (egui::ColorImage, bool) {
    let source = image.as_raw();
    let row = image.width() as usize;
    let mut converted = vec![egui::Color32::TRANSPARENT; source.len() / 4];
    let translucent = in_bands(&mut converted, row, |rows, band| {
        let mut translucent = false;
        for (p, out) in source[rows.start * row * 4..rows.end * row * 4].as_chunks::<4>().0.iter().zip(band) {
            translucent |= p[3] < 255;
            *out = egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]);
        }
        translucent
    });
    let size = [image.width() as usize, image.height() as usize];
    (egui::ColorImage { size, pixels: converted }, translucent.contains(&true))
}

/// `image::imageops::thumbnail` to `width` × `height`, and whether any source pixel is
/// translucent. When shrinking vertically each band of output rows is computed from its own
/// band of source rows.
/// `image` scaled down to fit within `max_width`×`max_height` with its proportions; a smaller
/// image keeps its size.
pub fn fit_within<I>(image: &I, max_width: u32, max_height: u32) -> RgbaImage
where
    I: image::GenericImageView<Pixel = image::Rgba<u8>>,
{
    let (w, h) = image.dimensions();
    let scale = (f64::from(max_width) / f64::from(w.max(1)))
        .min(f64::from(max_height) / f64::from(h.max(1)))
        .min(1.0);
    let size = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    image::imageops::thumbnail(image, size(w), size(h))
}

pub fn thumbnail(image: &RgbaImage, width: u32, height: u32) -> (RgbaImage, bool) {
    let (source_w, source_h) = image.dimensions();
    let translucent = |rows: Range<usize>| {
        let row = source_w as usize * 4;
        image.as_raw()[rows.start * row..rows.end * row].as_chunks::<4>().0.iter().any(|p| p[3] < 255)
    };
    if source_h < height {
        let small = image::imageops::thumbnail(image, width, height);
        return (small, translucent(0..source_h as usize));
    }
    let source_row = |row: usize| (row as f64 * f64::from(source_h) / f64::from(height)).ceil() as u32;
    let mut out = vec![0; width as usize * height as usize * 4];
    let bands = in_bands(&mut out, width as usize * 4, |rows, band| {
        let top = source_row(rows.start);
        let bottom = if rows.end == height as usize { source_h } else { source_row(rows.end) };
        let source = image::GenericImageView::view(image, 0, top, source_w, bottom - top);
        band.copy_from_slice(&image::imageops::thumbnail(&*source, width, rows.len() as u32));
        translucent(top as usize..bottom as usize)
    });
    let small = RgbaImage::from_raw(width, height, out).expect("RGBA buffer matches the image size");
    (small, bands.contains(&true))
}

/// The texture for `pixels`, downscaled to `limit` × `limit` when larger, and whether any
/// original pixel is translucent.
pub fn display_image(pixels: &RgbaImage, limit: u32) -> (egui::ColorImage, bool) {
    if pixels.width() > limit || pixels.height() > limit {
        let (small, has_alpha) = thumbnail(pixels, limit, limit);
        (color_image(&small).0, has_alpha)
    } else {
        color_image(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_within_keeps_the_proportions() {
        let wide = RgbaImage::new(900, 300);
        assert_eq!(fit_within(&wide, 600, 600).dimensions(), (600, 200));
        assert_eq!(fit_within(&wide, 300, 50).dimensions(), (150, 50));
        assert_eq!(fit_within(&RgbaImage::new(40, 20), 600, 600).dimensions(), (40, 20));
    }

    fn sample(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| image::Rgba([x as u8, y as u8, (x * 7 + y * 3) as u8, 255]))
    }

    #[test]
    fn orient_matches_the_image_crate_for_every_orientation() {
        for orientation in [
            Orientation::NoTransforms,
            Orientation::Rotate90,
            Orientation::Rotate180,
            Orientation::Rotate270,
            Orientation::FlipHorizontal,
            Orientation::FlipVertical,
            Orientation::Rotate90FlipH,
            Orientation::Rotate270FlipH,
        ] {
            let mut expected = DynamicImage::ImageRgba8(sample(7, 5));
            expected.apply_orientation(orientation);
            assert_eq!(orient(sample(7, 5), orientation), expected.into_rgba8(), "{orientation:?}");
        }
    }

    #[test]
    fn rgb_expands_to_opaque_rgba() {
        let rgb = image::RgbImage::from_fn(5, 3, |x, y| image::Rgb([x as u8, y as u8, 9]));
        let expected = DynamicImage::ImageRgb8(rgb.clone()).into_rgba8();
        assert_eq!(to_rgba(DynamicImage::ImageRgb8(rgb)), expected);
    }

    #[test]
    fn color_image_reports_translucency() {
        let mut image = sample(6, 4);
        let (opaque, translucent) = color_image(&image);
        assert!(!translucent);
        assert_eq!(opaque.pixels[6 + 2], egui::Color32::from_rgb(2, 1, 2 * 7 + 3));
        image.put_pixel(5, 3, image::Rgba([10, 20, 30, 128]));
        let (_, translucent) = color_image(&image);
        assert!(translucent);
    }

    #[test]
    fn thumbnail_keeps_size_and_colors_and_reports_translucency() {
        let mut image = RgbaImage::from_pixel(40, 30, image::Rgba([200, 100, 50, 255]));
        let (small, translucent) = thumbnail(&image, 16, 16);
        assert_eq!(small.dimensions(), (16, 16));
        assert!(small.pixels().all(|p| p.0 == [200, 100, 50, 255]));
        assert!(!translucent);
        image.put_pixel(39, 29, image::Rgba([0, 0, 0, 0]));
        assert!(thumbnail(&image, 16, 16).1);
        let (taller, _) = thumbnail(&image, 16, 64);
        assert_eq!(taller.dimensions(), (16, 64));
    }

    #[test]
    fn transform_matches_a_single_pass() {
        let image = sample(9, 6);
        let srgb = moxcms::ColorProfile::new_srgb();
        let to_p3 = srgb
            .create_transform_8bit(
                moxcms::Layout::Rgba,
                &moxcms::ColorProfile::new_display_p3(),
                moxcms::Layout::Rgba,
                moxcms::TransformOptions::default(),
            )
            .unwrap();
        let mut expected = vec![0; image.as_raw().len()];
        to_p3.transform(image.as_raw(), &mut expected).unwrap();
        assert_eq!(transform(&image, to_p3.as_ref()).unwrap().into_raw(), expected);
    }
}
