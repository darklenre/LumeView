//! Neighbourhood filters: each output pixel depends on the pixels around it. Every pass reads the
//! source and writes bands of output rows on every core; alpha is kept unless a filter says
//! otherwise.

use crate::pixels::in_bands;
use image::RgbaImage;

/// A new image whose pixel at (x, y) is `pixel(x, y)`, computed in bands of rows.
pub(crate) fn banded(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4] + Sync) -> RgbaImage {
    let mut out = RgbaImage::new(width, height);
    if width == 0 || height == 0 {
        return out;
    }
    let row_len = width as usize * 4;
    in_bands(&mut out, row_len, |rows, band| {
        for (y, row) in rows.zip(band.chunks_exact_mut(row_len)) {
            for (x, item) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *item = pixel(x as u32, y as u32);
            }
        }
    });
    out
}

/// The pixel at (x, y), with coordinates outside the image clamped to its edge.
fn clamped(source: &RgbaImage, x: i64, y: i64) -> [u8; 4] {
    let x = x.clamp(0, i64::from(source.width()) - 1) as u32;
    let y = y.clamp(0, i64::from(source.height()) - 1) as u32;
    source.get_pixel(x, y).0
}

fn to_u8(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

fn luma([r, g, b, _]: [u8; 4]) -> f32 {
    0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)
}

/// A well-mixed pseudo-random number for (x, y), the same on every run and in every band.
fn hash(x: u32, y: u32, salt: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// A new image whose row y is filled by `row(y, pixels)`, computed in bands of rows.
fn banded_rows(width: u32, height: u32, row: impl Fn(u32, &mut [[u8; 4]]) + Sync) -> RgbaImage {
    let mut out = RgbaImage::new(width, height);
    if width == 0 || height == 0 {
        return out;
    }
    let row_len = width as usize * 4;
    in_bands(&mut out, row_len, |rows, band| {
        for (y, pixels) in rows.zip(band.chunks_exact_mut(row_len)) {
            row(y as u32, pixels.as_chunks_mut::<4>().0);
        }
    });
    out
}

/// The image mirrored along its diagonal: rows become columns.
fn transpose(source: &RgbaImage) -> RgbaImage {
    let (w, h) = source.dimensions();
    banded_rows(h, w, |column, pixels| {
        for (y, pixel) in pixels.iter_mut().enumerate() {
            *pixel = source.get_pixel(column, y as u32).0;
        }
    })
}

/// Widths of three box blurs whose succession approximates a Gaussian of `sigma`.
fn box_radii(sigma: f32) -> [usize; 3] {
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut lower = ideal.floor() as i32;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1);
    let wl = lower as f32;
    let small = ((12.0 * sigma * sigma - 3.0 * wl * wl - 12.0 * wl - 9.0) / (-4.0 * wl - 4.0)).round() as i32;
    std::array::from_fn(|i| {
        let width = if (i as i32) < small { lower } else { lower + 2 };
        (width as usize - 1) / 2
    })
}

/// Box blurs every row of `image` in place, once for each radius.
fn blur_rows(image: &mut RgbaImage, radii: [usize; 3]) {
    let w = image.width() as usize;
    if w == 0 {
        return;
    }
    in_bands(image, w * 4, |_, band| {
        let mut line = vec![[0u8; 4]; w];
        for row in band.chunks_exact_mut(w * 4) {
            let pixels = row.as_chunks_mut::<4>().0;
            for &radius in &radii {
                line.copy_from_slice(pixels);
                let width = (2 * radius + 1) as u32;
                let at = |i: isize| line[i.clamp(0, w as isize - 1) as usize];
                let mut sum = [0u32; 4];
                for i in -(radius as isize)..=radius as isize {
                    for (s, v) in sum.iter_mut().zip(at(i)) {
                        *s += u32::from(v);
                    }
                }
                for (x, pixel) in pixels.iter_mut().enumerate() {
                    *pixel = sum.map(|s| ((s + width / 2) / width) as u8);
                    let (enter, leave) = (at((x + radius + 1) as isize), at(x as isize - radius as isize));
                    for c in 0..4 {
                        sum[c] = sum[c] + u32::from(enter[c]) - u32::from(leave[c]);
                    }
                }
            }
        }
    });
}

/// Gaussian-like blur of radius `sigma` pixels: three box blurs along the rows, then along the
/// columns, on every core.
pub fn blur(source: &RgbaImage, sigma: f32) -> RgbaImage {
    if sigma <= 0.0 || source.width() == 0 || source.height() == 0 {
        return source.clone();
    }
    let radii = box_radii(sigma);
    let mut rows = source.clone();
    blur_rows(&mut rows, radii);
    let mut columns = transpose(&rows);
    blur_rows(&mut columns, radii);
    transpose(&columns)
}

/// Unsharp mask: `amount` 1–99 sets how strongly edges are lifted.
pub fn sharpen(source: &RgbaImage, amount: u8) -> RgbaImage {
    let blurred = blur(source, 1.2);
    let k = f32::from(amount) / 25.0;
    banded(source.width(), source.height(), |x, y| {
        let original = source.get_pixel(x, y).0;
        let soft = blurred.get_pixel(x, y).0;
        let mut out = original;
        for c in 0..3 {
            let v = f32::from(original[c]);
            out[c] = to_u8(v + k * (v - f32::from(soft[c])));
        }
        out
    })
}

/// Median of each colour channel over a square of side 2·`radius`+1; removes speckle noise.
/// Each row slides a histogram of the window along, adding and removing one column per step.
pub fn median(source: &RgbaImage, radius: u8) -> RgbaImage {
    let r = i64::from(radius.max(1));
    let (w, _) = source.dimensions();
    let half = ((2 * r + 1) * (2 * r + 1) / 2) as u32;
    banded_rows(w, source.height(), |y, pixels| {
        let mut histogram = [[0u32; 256]; 3];
        let column = |histogram: &mut [[u32; 256]; 3], x: i64, add: bool| {
            for dy in -r..=r {
                let p = clamped(source, x, i64::from(y) + dy);
                for c in 0..3 {
                    let count = &mut histogram[c][usize::from(p[c])];
                    if add {
                        *count += 1;
                    } else {
                        *count -= 1;
                    }
                }
            }
        };
        for dx in -r..=r {
            column(&mut histogram, dx, true);
        }
        for x in 0..i64::from(w) {
            let pixel = &mut pixels[x as usize];
            *pixel = source.get_pixel(x as u32, y).0;
            for c in 0..3 {
                let mut seen = 0;
                pixel[c] = histogram[c]
                    .iter()
                    .position(|&n| {
                        seen += n;
                        seen > half
                    })
                    .unwrap_or(255) as u8;
            }
            column(&mut histogram, x - r, false);
            column(&mut histogram, x + r + 1, true);
        }
    })
}

/// Grey relief lit from the top left.
pub fn emboss(source: &RgbaImage) -> RgbaImage {
    const KERNEL: [[f32; 3]; 3] = [[-1.0, -1.0, 0.0], [-1.0, 0.0, 1.0], [0.0, 1.0, 1.0]];
    banded(source.width(), source.height(), |x, y| {
        let mut sum = 128.0;
        for (dy, row) in KERNEL.iter().enumerate() {
            for (dx, k) in row.iter().enumerate() {
                sum += k * luma(clamped(source, i64::from(x) + dx as i64 - 1, i64::from(y) + dy as i64 - 1));
            }
        }
        let v = to_u8(sum);
        [v, v, v, source.get_pixel(x, y)[3]]
    })
}

/// Edges in their own colour on black: the Sobel gradient of each channel.
pub fn edges(source: &RgbaImage) -> RgbaImage {
    banded(source.width(), source.height(), |x, y| {
        let at = |dx: i64, dy: i64| clamped(source, i64::from(x) + dx, i64::from(y) + dy);
        let mut out = [0, 0, 0, source.get_pixel(x, y)[3]];
        for (c, value) in out.iter_mut().take(3).enumerate() {
            let v = |dx, dy| f32::from(at(dx, dy)[c]);
            let gx = v(1, -1) + 2.0 * v(1, 0) + v(1, 1) - v(-1, -1) - 2.0 * v(-1, 0) - v(-1, 1);
            let gy = v(-1, 1) + 2.0 * v(0, 1) + v(1, 1) - v(-1, -1) - 2.0 * v(0, -1) - v(1, -1);
            *value = to_u8((gx * gx + gy * gy).sqrt());
        }
        out
    })
}

/// Oil painting: each pixel takes the mean colour of the most common brightness around it.
pub fn oil_paint(source: &RgbaImage, radius: u8) -> RgbaImage {
    const LEVELS: usize = 20;
    let r = i64::from(radius.max(1));
    banded(source.width(), source.height(), |x, y| {
        let mut count = [0u32; LEVELS];
        let mut sums = [[0u32; 3]; LEVELS];
        for dy in -r..=r {
            for dx in -r..=r {
                let p = clamped(source, i64::from(x) + dx, i64::from(y) + dy);
                let level = (luma(p) as usize * LEVELS / 256).min(LEVELS - 1);
                count[level] += 1;
                for c in 0..3 {
                    sums[level][c] += u32::from(p[c]);
                }
            }
        }
        let best = (0..LEVELS).max_by_key(|&level| count[level]).unwrap_or(0);
        let n = count[best].max(1);
        let s = sums[best];
        [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, source.get_pixel(x, y)[3]]
    })
}

/// Scatters pixels: each one takes the colour of a random neighbour up to `amount` pixels away.
pub fn explosion(source: &RgbaImage, amount: u8) -> RgbaImage {
    let a = u32::from(amount.max(1));
    let span = 2 * a + 1;
    banded(source.width(), source.height(), |x, y| {
        let dx = i64::from(hash(x, y, 1) % span) - i64::from(a);
        let dy = i64::from(hash(x, y, 2) % span) - i64::from(a);
        clamped(source, i64::from(x) + dx, i64::from(y) + dy)
    })
}

/// Blocks of `size`×`size` pixels, each filled with its mean colour.
pub fn pixelize(source: &RgbaImage, size: u32) -> RgbaImage {
    let size = size.max(1);
    let (w, h) = source.dimensions();
    let columns = w.div_ceil(size) as usize;
    let rows = h.div_ceil(size) as usize;
    let mut sums = vec![[0u64; 5]; columns * rows];
    for (x, y, p) in source.enumerate_pixels() {
        let cell = &mut sums[(y / size) as usize * columns + (x / size) as usize];
        for c in 0..4 {
            cell[c] += u64::from(p[c]);
        }
        cell[4] += 1;
    }
    let means: Vec<[u8; 4]> =
        sums.iter().map(|s| std::array::from_fn(|c| (s[c] / s[4].max(1)) as u8)).collect();
    banded(w, h, |x, y| means[(y / size) as usize * columns + (x / size) as usize])
}

/// A raised button: a light bevel `width` pixels wide on the top and left edges, a dark one on
/// the bottom and right.
pub fn button_3d(source: &RgbaImage, width: u32) -> RgbaImage {
    let (w, h) = source.dimensions();
    let bevel = width.max(1);
    banded(w, h, |x, y| {
        let mut p = source.get_pixel(x, y).0;
        let near_light = x.min(y);
        let near_dark = (w - 1 - x).min(h - 1 - y);
        if near_light.min(near_dark) < bevel {
            let lighten = near_light < near_dark || (near_light == near_dark && x + y < w.min(h));
            for v in &mut p[..3] {
                *v = if lighten { *v + (255 - *v) / 2 } else { *v / 2 };
            }
        }
        p
    })
}

/// Stained glass: irregular cells about `size` pixels wide, each in its mean colour, separated
/// by dark lead lines.
pub fn stained_glass(source: &RgbaImage, size: u32) -> RgbaImage {
    let size = size.max(3);
    let (w, h) = source.dimensions();
    let columns = w.div_ceil(size);
    let rows = h.div_ceil(size);
    let seed = |cx: u32, cy: u32| {
        ((cx * size + hash(cx, cy, 3) % size) as f32, (cy * size + hash(cx, cy, 4) % size) as f32)
    };
    // The nearest and second nearest seed distances and the nearest seed's cell.
    let nearest = |x: u32, y: u32| {
        let (cx, cy) = (x / size, y / size);
        let (mut best, mut second, mut cell) = (f32::MAX, f32::MAX, 0usize);
        for ny in cy.saturating_sub(1)..=(cy + 1).min(rows - 1) {
            for nx in cx.saturating_sub(1)..=(cx + 1).min(columns - 1) {
                let (sx, sy) = seed(nx, ny);
                let d = ((x as f32 - sx).powi(2) + (y as f32 - sy).powi(2)).sqrt();
                if d < best {
                    second = best;
                    best = d;
                    cell = (ny * columns + nx) as usize;
                } else if d < second {
                    second = d;
                }
            }
        }
        (best, second, cell)
    };
    // The nearest cell of every pixel, with the top bit set on lead lines.
    const LEAD: u32 = 1 << 31;
    let mut cells = vec![0u32; w as usize * h as usize];
    in_bands(&mut cells, w as usize, |band_rows, band| {
        for (y, row) in band_rows.zip(band.chunks_exact_mut(w as usize)) {
            for (x, cell) in row.iter_mut().enumerate() {
                let (best, second, nearest_cell) = nearest(x as u32, y as u32);
                *cell = nearest_cell as u32 | if second - best < 1.5 { LEAD } else { 0 };
            }
        }
    });
    let mut sums = vec![[0u64; 4]; (columns * rows) as usize];
    for (p, &cell) in source.pixels().zip(&cells) {
        let sum = &mut sums[(cell & !LEAD) as usize];
        for c in 0..3 {
            sum[c] += u64::from(p[c]);
        }
        sum[3] += 1;
    }
    let means: Vec<[u8; 3]> =
        sums.iter().map(|s| std::array::from_fn(|c| (s[c] / s[3].max(1)) as u8)).collect();
    banded(w, h, |x, y| {
        let cell = cells[y as usize * w as usize + x as usize];
        let alpha = source.get_pixel(x, y)[3];
        if cell & LEAD != 0 {
            [30, 30, 30, alpha]
        } else {
            let [r, g, b] = means[cell as usize];
            [r, g, b, alpha]
        }
    })
}

/// Where the tilt-shift effect keeps the image sharp.
#[derive(Clone, Copy, PartialEq)]
pub struct Focus {
    /// Centre of the sharp zone, 0 at the top and 1 at the bottom.
    pub center: f32,
    /// Height (or, for a circle, diameter) of the sharp zone as a fraction of the image height.
    pub size: f32,
    /// A round sharp zone in the middle of the band instead of the whole band.
    pub circle: bool,
}

/// Miniature effect: the image blurs with distance from the sharp zone and gains saturation.
pub fn tilt_shift(source: &RgbaImage, focus: Focus, sigma: f32, saturation: f32) -> RgbaImage {
    let (w, h) = source.dimensions();
    let blurred = blur(source, sigma);
    let (cx, cy) = (w as f32 / 2.0, focus.center * h as f32);
    let half = focus.size * h as f32 / 2.0;
    let fade = h as f32 / 4.0;
    banded(w, h, |x, y| {
        let distance = if focus.circle {
            ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt()
        } else {
            (y as f32 - cy).abs()
        };
        let t = ((distance - half) / fade).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t);
        let sharp = source.get_pixel(x, y).0;
        let soft = blurred.get_pixel(x, y).0;
        let mixed: [f32; 3] =
            std::array::from_fn(|c| f32::from(sharp[c]) * (1.0 - weight) + f32::from(soft[c]) * weight);
        let gray = 0.2126 * mixed[0] + 0.7152 * mixed[1] + 0.0722 * mixed[2];
        let [r, g, b] = mixed.map(|v| to_u8(gray + (v - gray) * saturation / 100.0));
        [r, g, b, sharp[3]]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn checker(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            if (x + y) % 2 == 0 {
                Rgba([200, 40, 10, 90])
            } else {
                Rgba([20, 160, 240, 90])
            }
        })
    }

    #[test]
    fn flat_images_stay_flat_and_keep_alpha() {
        let flat = RgbaImage::from_pixel(9, 7, Rgba([120, 60, 30, 77]));
        for result in [
            sharpen(&flat, 99),
            median(&flat, 3),
            oil_paint(&flat, 3),
            explosion(&flat, 5),
            pixelize(&flat, 4),
            tilt_shift(&flat, Focus { center: 0.5, size: 0.2, circle: false }, 3.0, 100.0),
        ] {
            assert_eq!(result, flat);
        }
        assert!(emboss(&flat).pixels().all(|p| p.0 == [128, 128, 128, 77]));
        assert!(edges(&flat).pixels().all(|p| p.0 == [0, 0, 0, 77]));
    }

    #[test]
    fn median_removes_a_single_speck() {
        let mut image = RgbaImage::from_pixel(5, 5, Rgba([10, 10, 10, 255]));
        image.put_pixel(2, 2, Rgba([250, 250, 250, 255]));
        assert_eq!(median(&image, 1).get_pixel(2, 2).0, [10, 10, 10, 255]);
    }

    #[test]
    fn median_matches_sorting_every_window() {
        let image = RgbaImage::from_fn(13, 9, |x, y| {
            Rgba([(hash(x, y, 7) % 256) as u8, (x * 19) as u8, (y * 23) as u8, 200])
        });
        for radius in [1u8, 2] {
            let r = i64::from(radius);
            let fast = median(&image, radius);
            for (x, y, pixel) in fast.enumerate_pixels() {
                for c in 0..3 {
                    let mut window: Vec<u8> = (-r..=r)
                        .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
                        .map(|(dx, dy)| clamped(&image, i64::from(x) + dx, i64::from(y) + dy)[c])
                        .collect();
                    window.sort_unstable();
                    assert_eq!(pixel[c], window[window.len() / 2], "({x}, {y}) channel {c}");
                }
                assert_eq!(pixel[3], 200);
            }
        }
    }

    #[test]
    fn blur_spreads_a_point_evenly() {
        let mut image = RgbaImage::from_pixel(21, 21, Rgba([0, 0, 0, 255]));
        image.put_pixel(10, 10, Rgba([255, 255, 255, 255]));
        let soft = blur(&image, 2.0);
        let v = |x: u32, y: u32| soft.get_pixel(x, y)[0];
        assert!(v(10, 10) < 255 && v(10, 10) > 0);
        assert_eq!(v(8, 10), v(12, 10));
        assert_eq!(v(10, 8), v(8, 10));
        assert!(v(10, 10) > v(12, 10) && v(12, 10) > v(16, 10));
        assert_eq!(transpose(&transpose(&image)), image);
    }

    #[test]
    fn sharpen_increases_contrast_at_an_edge() {
        let image = RgbaImage::from_fn(10, 1, |x, _| if x < 5 { Rgba([100; 4]) } else { Rgba([150; 4]) });
        let sharp = sharpen(&image, 50);
        assert!(sharp.get_pixel(4, 0)[0] < 100);
        assert!(sharp.get_pixel(5, 0)[0] > 150);
    }

    #[test]
    fn pixelize_fills_blocks_with_their_mean() {
        let image = RgbaImage::from_fn(4, 2, |x, _| Rgba([(x * 20) as u8, 0, 0, 255]));
        let blocks = pixelize(&image, 2);
        assert_eq!(blocks.get_pixel(0, 1).0, [10, 0, 0, 255]);
        assert_eq!(blocks.get_pixel(3, 0).0, [50, 0, 0, 255]);
    }

    #[test]
    fn button_lightens_top_left_and_darkens_bottom_right() {
        let image = RgbaImage::from_pixel(10, 10, Rgba([100, 100, 100, 255]));
        let button = button_3d(&image, 2);
        assert_eq!(button.get_pixel(0, 5)[0], 177);
        assert_eq!(button.get_pixel(9, 5)[0], 50);
        assert_eq!(button.get_pixel(5, 5)[0], 100);
    }

    #[test]
    fn stained_glass_draws_lead_between_cells() {
        let glass = stained_glass(&checker(40, 30), 10);
        assert!(glass.pixels().any(|p| p.0 == [30, 30, 30, 90]));
        assert!(glass.pixels().any(|p| p.0 != [30, 30, 30, 90]));
        assert!(glass.pixels().all(|p| p[3] == 90));
    }

    #[test]
    fn tilt_shift_keeps_the_focus_band_sharp() {
        let image = checker(20, 40);
        let tilted = tilt_shift(&image, Focus { center: 0.5, size: 0.2, circle: false }, 2.0, 100.0);
        assert_eq!(tilted.get_pixel(5, 20), image.get_pixel(5, 20));
        assert_ne!(tilted.get_pixel(5, 0), image.get_pixel(5, 0));
    }

    #[test]
    fn explosion_is_repeatable() {
        let image = checker(16, 16);
        assert_eq!(explosion(&image, 4), explosion(&image, 4));
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// Times every filter on a 24 MP image: `cargo test --release --bin lumeview filters_on_24_mp -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn filters_on_24_mp() {
        let image = RgbaImage::from_fn(6000, 4000, |x, y| {
            image::Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 256) as u8, 255])
        });
        let time = |name: &str, run: &dyn Fn() -> RgbaImage| {
            let start = std::time::Instant::now();
            std::hint::black_box(run());
            eprintln!("{name}: {:?}", start.elapsed());
        };
        time("blur 6", &|| blur(&image, 6.0));
        time("sharpen", &|| sharpen(&image, 30));
        time("median 1", &|| median(&image, 1));
        time("median 6", &|| median(&image, 6));
        time("emboss", &|| emboss(&image));
        time("edges", &|| edges(&image));
        time("oil paint 3", &|| oil_paint(&image, 3));
        time("oil paint 6", &|| oil_paint(&image, 6));
        time("explosion", &|| explosion(&image, 5));
        time("pixelize", &|| pixelize(&image, 10));
        time("button", &|| button_3d(&image, 10));
        time("stained glass", &|| stained_glass(&image, 24));
        time("tilt-shift", &|| {
            tilt_shift(&image, Focus { center: 0.5, size: 0.2, circle: false }, 6.0, 130.0)
        });
        time("auto levels", &|| crate::colors::auto_levels(&image));
        time("reduce 256", &|| crate::colors::reduce_colors(&image, 256, true));
    }
}
