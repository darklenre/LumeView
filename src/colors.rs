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

/// The distinct colours of `image`, in order of first appearance, when there are at most `limit`.
pub fn palette(image: &RgbaImage, limit: usize) -> Option<Vec<[u8; 3]>> {
    let mut seen = std::collections::HashSet::new();
    let mut colors = Vec::new();
    for p in image.pixels() {
        let rgb = [p[0], p[1], p[2]];
        if seen.insert(rgb) {
            colors.push(rgb);
            if colors.len() > limit {
                return None;
            }
        }
    }
    Some(colors)
}

/// The image with each colour of `changes` replaced by its new value; alpha is kept.
pub fn replace_exact(image: &RgbaImage, changes: &[([u8; 3], [u8; 3])]) -> RgbaImage {
    let map: std::collections::HashMap<[u8; 3], [u8; 3]> = changes.iter().copied().collect();
    let mut result = image.clone();
    for p in result.pixels_mut() {
        if let Some(new) = map.get(&[p[0], p[1], p[2]]) {
            p.0[..3].copy_from_slice(new);
        }
    }
    result
}

/// The image with every pixel replaced by the nearest colour of `palette`; alpha is kept.
pub fn remap(image: &RgbaImage, palette: &[[u8; 3]]) -> RgbaImage {
    let mut result = image.clone();
    let mut known = std::collections::HashMap::new();
    for p in result.pixels_mut() {
        let rgb = [p[0], p[1], p[2]];
        let nearest = *known.entry(rgb).or_insert_with(|| {
            palette
                .iter()
                .copied()
                .min_by_key(|c| (0..3).map(|i| (i32::from(c[i]) - i32::from(rgb[i])).pow(2)).sum::<i32>())
                .unwrap_or(rgb)
        });
        p.0[..3].copy_from_slice(&nearest);
    }
    result
}

/// `palette` as a JASC-PAL text file.
pub fn jasc_palette(palette: &[[u8; 3]]) -> String {
    let mut text = format!("JASC-PAL\r\n0100\r\n{}\r\n", palette.len());
    for [r, g, b] in palette {
        text.push_str(&format!("{r} {g} {b}\r\n"));
    }
    text
}

/// The colours of a JASC-PAL text file.
pub fn parse_jasc_palette(text: &str) -> Option<Vec<[u8; 3]>> {
    let mut lines = text.lines().map(str::trim);
    if lines.next()? != "JASC-PAL" {
        return None;
    }
    lines.next()?;
    let count: usize = lines.next()?.parse().ok()?;
    let colors: Vec<[u8; 3]> = lines
        .take(count)
        .map(|line| {
            let values: Vec<u8> = line.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            <[u8; 3]>::try_from(values).ok()
        })
        .collect::<Option<_>>()?;
    (colors.len() == count && count > 0).then_some(colors)
}

/// Pixel counts per value of the red, green and blue channels and of the luminance, over the
/// whole image or inside `crop`.
pub fn histogram(image: &RgbaImage, crop: Option<crate::model::Crop>) -> [[u32; 256]; 4] {
    let crop = crop.unwrap_or(crate::model::Crop { x: 0, y: 0, w: image.width(), h: image.height() });
    let mut counts = [[0u32; 256]; 4];
    for y in crop.y..(crop.y + crop.h).min(image.height()) {
        for x in crop.x..(crop.x + crop.w).min(image.width()) {
            let p = image.get_pixel(x, y);
            for c in 0..3 {
                counts[c][usize::from(p[c])] += 1;
            }
            let luma = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])).round();
            counts[3][luma as usize] += 1;
        }
    }
    counts
}

/// The mean value of a histogram's channel.
pub fn mean(counts: &[u32; 256]) -> f64 {
    let total: u64 = counts.iter().map(|&n| u64::from(n)).sum();
    if total == 0 {
        return 0.0;
    }
    counts.iter().enumerate().map(|(v, &n)| v as f64 * f64::from(n)).sum::<f64>() / total as f64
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
    fn histogram_counts_channels_inside_the_crop() {
        let image = RgbaImage::from_fn(4, 2, |x, _| Rgba([x as u8 * 10, 50, 255, 255]));
        let counts = histogram(&image, None);
        assert_eq!(counts[0][0], 2);
        assert_eq!(counts[1][50], 8);
        assert_eq!(counts[2][255], 8);
        assert_eq!(mean(&counts[0]), 15.0);
        let inside = histogram(&image, Some(crate::model::Crop { x: 2, y: 0, w: 2, h: 1 }));
        assert_eq!(inside[0][20] + inside[0][30], 2);
        assert_eq!(inside[1].iter().sum::<u32>(), 2);
    }

    #[test]
    fn palettes_list_replace_remap_and_round_trip() {
        let image =
            RgbaImage::from_fn(
                4,
                1,
                |x, _| if x < 2 { Rgba([10, 20, 30, 255]) } else { Rgba([200, 0, 0, 9]) },
            );
        assert_eq!(palette(&image, 256), Some(vec![[10, 20, 30], [200, 0, 0]]));
        assert_eq!(palette(&image, 1), None);
        let replaced = replace_exact(&image, &[([200, 0, 0], [0, 255, 0])]);
        assert_eq!(replaced.get_pixel(3, 0).0, [0, 255, 0, 9]);
        let remapped = remap(&image, &[[0, 0, 0], [255, 0, 0]]);
        assert_eq!(remapped.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(remapped.get_pixel(2, 0).0, [255, 0, 0, 9]);
        let text = jasc_palette(&[[1, 2, 3], [4, 5, 6]]);
        assert_eq!(parse_jasc_palette(&text), Some(vec![[1, 2, 3], [4, 5, 6]]));
        assert_eq!(parse_jasc_palette("GIMP Palette"), None);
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
