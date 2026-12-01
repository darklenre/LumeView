//! Colour passes that need statistics of the whole image: automatic levels and colour
//! reduction with an optimised palette.

use image::RgbaImage;

/// Share of the darkest and of the brightest pixels of each channel ignored when stretching.
const CLIP: f64 = 0.005;

/// Stretches each colour channel so that its range, ignoring the extreme 0.5% at both ends,
/// covers 0–255. Channels that are almost flat are left alone.
pub fn auto_levels(source: &RgbaImage) -> RgbaImage {
    let mut histograms = [[0u64; 256]; 3];
    for p in source.pixels() {
        for c in 0..3 {
            histograms[c][usize::from(p[c])] += 1;
        }
    }
    let total = u64::from(source.width()) * u64::from(source.height());
    let clip = (total as f64 * CLIP) as u64;
    let tables: [[u8; 256]; 3] = std::array::from_fn(|c| {
        let histogram = &histograms[c];
        let mut seen = 0;
        let low = histogram.iter().position(|&n| {
            seen += n;
            seen > clip
        });
        let mut seen = 0;
        let high = histogram.iter().rposition(|&n| {
            seen += n;
            seen > clip
        });
        match (low, high) {
            (Some(low), Some(high)) if high >= low + 10 => std::array::from_fn(|v| {
                let stretched = (v as f32 - low as f32) * 255.0 / (high - low) as f32;
                stretched.round().clamp(0.0, 255.0) as u8
            }),
            _ => std::array::from_fn(|v| v as u8),
        }
    });
    let mut result = source.clone();
    for p in result.pixels_mut() {
        for c in 0..3 {
            p[c] = tables[c][usize::from(p[c])];
        }
    }
    result
}

/// Reduces the image to at most `colors` colours. Two colours means black and white; more use
/// an optimised palette (NeuQuant). With `dither`, Floyd–Steinberg error diffusion spreads the
/// rounding error over the neighbouring pixels. Alpha is kept.
pub fn reduce_colors(source: &RgbaImage, colors: u16, dither: bool) -> RgbaImage {
    let quantizer = (colors > 2).then(|| {
        // The network learns from at most about a million pixels, spread over the image.
        let step = (source.pixels().len() / 1_000_000).max(1);
        let sample: Vec<u8> = source.pixels().step_by(step).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        color_quant::NeuQuant::new(10, usize::from(colors.min(256)), &sample)
    });
    // Palette index of every 24-bit colour met so far; u16::MAX marks a colour not looked up yet.
    let mut known = if quantizer.is_some() { vec![u16::MAX; 1 << 24] } else { Vec::new() };
    let mut nearest = |rgb: [f32; 3]| -> [u8; 3] {
        let [r, g, b] = rgb.map(|v| v.round() as u8);
        match &quantizer {
            Some(quantizer) => {
                let key = usize::from(r) << 16 | usize::from(g) << 8 | usize::from(b);
                if known[key] == u16::MAX {
                    known[key] = quantizer.index_of(&[r, g, b, 255]) as u16;
                }
                let [r, g, b, _] = quantizer.lookup(usize::from(known[key])).unwrap_or([r, g, b, 255]);
                [r, g, b]
            }
            None => {
                let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
                if luma < 128.0 {
                    [0, 0, 0]
                } else {
                    [255, 255, 255]
                }
            }
        }
    };
    let (w, h) = source.dimensions();
    let mut result = source.clone();
    let mut error = vec![[0f32; 3]; (w as usize + 2) * 2];
    let row = w as usize + 2;
    for y in 0..h {
        let (current, next) = error.split_at_mut(row);
        next.fill([0.0; 3]);
        for x in 0..w {
            let p = result.get_pixel_mut(x, y);
            let wanted: [f32; 3] = std::array::from_fn(|c| f32::from(p[c]) + current[x as usize + 1][c]);
            let chosen = nearest(wanted.map(|v| v.clamp(0.0, 255.0)));
            p.0[..3].copy_from_slice(&chosen);
            if dither {
                let i = x as usize + 1;
                for c in 0..3 {
                    let e = wanted[c] - f32::from(chosen[c]);
                    current[i + 1][c] += e * 7.0 / 16.0;
                    next[i - 1][c] += e * 3.0 / 16.0;
                    next[i][c] += e * 5.0 / 16.0;
                    next[i + 1][c] += e / 16.0;
                }
            }
        }
        error.copy_within(row.., 0);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn auto_levels_stretch_each_channel() {
        let image = RgbaImage::from_fn(200, 1, |x, _| {
            let v = 50 + (x * 3 / 4) as u8;
            Rgba([v, v / 2 + 100, 128, 60])
        });
        let adjusted = auto_levels(&image);
        let range = |c: usize| {
            let values: Vec<u8> = adjusted.pixels().map(|p| p[c]).collect();
            (*values.iter().min().unwrap(), *values.iter().max().unwrap())
        };
        assert!(range(0).0 <= 1 && range(0).1 >= 254);
        assert!(range(1).0 <= 1 && range(1).1 >= 254);
        assert_eq!(range(2), (128, 128));
        assert!(adjusted.pixels().all(|p| p[3] == 60));
    }

    #[test]
    fn two_colors_are_black_and_white() {
        let gradient = RgbaImage::from_fn(64, 8, |x, _| Rgba([(x * 4) as u8, (x * 4) as u8, 0, 200]));
        for dither in [false, true] {
            let reduced = reduce_colors(&gradient, 2, dither);
            assert!(reduced.pixels().all(|p| matches!(p.0, [0, 0, 0, 200] | [255, 255, 255, 200])));
        }
        let dithered = reduce_colors(&gradient, 2, true);
        let white_in_dark_half = (0..32)
            .flat_map(|x| (0..8).map(move |y| (x, y)))
            .filter(|&(x, y)| dithered.get_pixel(x, y)[0] == 255)
            .count();
        assert!(white_in_dark_half > 0, "dithering mixes white into the darker half");
    }

    #[test]
    fn palette_reduction_limits_the_colors() {
        let image = RgbaImage::from_fn(32, 32, |x, y| Rgba([(x * 8) as u8, (y * 8) as u8, 90, 255]));
        let reduced = reduce_colors(&image, 16, false);
        let distinct: std::collections::HashSet<[u8; 4]> = reduced.pixels().map(|p| p.0).collect();
        assert!(distinct.len() <= 16, "{} colours", distinct.len());
    }
}
