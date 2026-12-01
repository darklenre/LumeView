use crate::error::Error;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Crop ratio presets with their labels; `-1.0` stands for the original image ratio.
pub const RATIOS: [(&str, Option<f32>); 7] = [
    ("Free", None),
    ("1:1", Some(1.0)),
    ("16:9", Some(16.0 / 9.0)),
    ("9:16", Some(9.0 / 16.0)),
    ("10:16", Some(10.0 / 16.0)),
    ("8:16", Some(8.0 / 16.0)),
    ("Original", Some(-1.0)),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Crop {
    pub fn invert_ratio(self, image_width: u32, image_height: u32) -> Self {
        let scale = (f64::from(image_width) / f64::from(self.h))
            .min(f64::from(image_height) / f64::from(self.w))
            .min(1.0);
        let w = ((f64::from(self.h) * scale).round() as u32).clamp(1, image_width);
        let h = ((f64::from(self.w) * scale).round() as u32).clamp(1, image_height);
        let center_axis = |origin, old_size, new_size, max_origin| {
            let offset = (i64::from(old_size) - i64::from(new_size)) / 2;
            (i64::from(origin) + offset).clamp(0, i64::from(max_origin)) as u32
        };
        Self {
            x: center_axis(self.x, self.w, w, image_width - w),
            y: center_axis(self.y, self.h, h, image_height - h),
            w,
            h,
        }
    }

    /// Alt-drag: resize opposing edges around the original center, in image pixels.
    pub fn resize_centered(self, handle: u8, dx: i64, dy: i64, iw: u32, ih: u32, ratio: Option<f32>) -> Self {
        let c = self.bounded(iw, ih);
        let cx = 2 * u64::from(c.x) + u64::from(c.w);
        let cy = 2 * u64::from(c.y) + u64::from(c.h);
        let maxw = cx.min(2 * u64::from(iw) - cx) as u32;
        let maxh = cy.min(2 * u64::from(ih) - cy) as u32;
        let horizontal = matches!(handle, 2..=7);
        let vertical = matches!(handle, 2..=5 | 8 | 9);
        let left = matches!(handle, 2 | 4 | 6);
        let top = matches!(handle, 2 | 3 | 8);
        let mut w = if horizontal {
            (c.w as f64 + 2.0 * dx as f64 * if left { -1.0 } else { 1.0 }).max(1.0)
        } else {
            c.w as f64
        };
        let mut h = if vertical {
            (c.h as f64 + 2.0 * dy as f64 * if top { -1.0 } else { 1.0 }).max(1.0)
        } else {
            c.h as f64
        };
        if let Some(r) = ratio.filter(|r| r.is_finite() && *r > 0.0) {
            let r = f64::from(r);
            if !vertical {
                h = w / r;
            } else if !horizontal || w / h > r {
                w = h * r;
            } else {
                h = w / r;
            }
            let scale = (maxw as f64 / w).min(maxh as f64 / h).min(1.0);
            w *= scale;
            h *= scale;
        }
        // Keep the original odd/even dimensions so integer coordinates preserve
        // the center exactly, including selections centered on half a pixel.
        let snap = |value: f64, original: u32, maximum: u32| {
            let parity = original % 2;
            let minimum = if parity == 0 { 2 } else { 1 };
            (((value - parity as f64) / 2.0).round() * 2.0 + parity as f64)
                .clamp(minimum as f64, maximum as f64) as u32
        };
        let w = snap(w, c.w, maxw);
        let h = snap(h, c.h, maxh);
        Self { x: ((cx - u64::from(w)) / 2) as u32, y: ((cy - u64::from(h)) / 2) as u32, w, h }
    }
    pub fn resize_side(self, side: u8, delta: i64, iw: u32, ih: u32, ratio: Option<f32>) -> Self {
        let mut c = self;
        let horizontal = side == 6 || side == 7;
        if horizontal {
            let right = self.x + self.w;
            if side == 6 {
                c.x = (self.x as i64 + delta).clamp(0, right as i64 - 1) as u32;
                c.w = right - c.x;
            } else {
                c.w = (self.w as i64 + delta).clamp(1, (iw - self.x) as i64) as u32;
            }
            if let Some(r) = ratio {
                let cy = self.y as f64 + self.h as f64 / 2.0;
                let maxh = (2.0 * cy.min(ih as f64 - cy)).floor().max(1.0) as u32;
                c.w = c.w.min((maxh as f64 * r as f64).floor().max(1.0) as u32);
                c.h = (c.w as f64 / r as f64).round().max(1.0).min(maxh as f64) as u32;
                c.y = (cy - c.h as f64 / 2.0).round().max(0.0) as u32;
                if side == 6 {
                    c.x = right - c.w;
                }
            }
        } else {
            let bottom = self.y + self.h;
            if side == 8 {
                c.y = (self.y as i64 + delta).clamp(0, bottom as i64 - 1) as u32;
                c.h = bottom - c.y;
            } else {
                c.h = (self.h as i64 + delta).clamp(1, (ih - self.y) as i64) as u32;
            }
            if let Some(r) = ratio {
                let cx = self.x as f64 + self.w as f64 / 2.0;
                let maxw = (2.0 * cx.min(iw as f64 - cx)).floor().max(1.0) as u32;
                c.h = c.h.min((maxw as f64 / r as f64).floor().max(1.0) as u32);
                c.w = (c.h as f64 * r as f64).round().max(1.0).min(maxw as f64) as u32;
                c.x = (cx - c.w as f64 / 2.0).round().max(0.0) as u32;
                if side == 8 {
                    c.y = bottom - c.h;
                }
            }
        }
        c.bounded(iw, ih)
    }
    pub fn bounded(self, w: u32, h: u32) -> Self {
        let x = self.x.min(w.saturating_sub(1));
        let y = self.y.min(h.saturating_sub(1));
        Self { x, y, w: self.w.max(1).min(w - x), h: self.h.max(1).min(h - y) }
    }
    pub fn aligned(self, iw: u32, ih: u32, mcu: (u32, u32)) -> Self {
        let r = self.bounded(iw, ih);
        let x = r.x / mcu.0 * mcu.0;
        let y = r.y / mcu.1 * mcu.1;
        // Keep the exact right/bottom edges. Only the origin must align.
        Self { x, y, w: r.x + r.w - x, h: r.y + r.h - y }
    }
    pub fn centered(w: u32, h: u32, ratio: Option<f32>) -> Self {
        let (cw, ch) = if let Some(r) = ratio {
            if w as f32 / h as f32 > r {
                ((h as f32 * r).round() as u32, h)
            } else {
                (w, (w as f32 / r).round() as u32)
            }
        } else {
            (w, h)
        };
        Self { x: (w - cw.min(w)) / 2, y: (h - ch.min(h)) / 2, w: cw, h: ch }.bounded(w, h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fit {
    Original,
    Large,
    All,
    Stretch,
    Width,
    Height,
    SmallSide,
    Custom,
}

#[derive(Debug, PartialEq)]
pub enum WheelAction {
    Zoom,
    Pan,
    Navigate,
}

/// Initial scroll offset; dimensions that fit stay centered.
pub fn initial_pan(size: (f32, f32), view: (f32, f32), top_left: bool, fit: Fit) -> (f32, f32) {
    let x = ((size.0 - view.0) / 2.0).max(0.0);
    let y = ((size.1 - view.1) / 2.0).max(0.0);
    (if top_left { x } else { 0.0 }, if top_left || fit == Fit::Width { y } else { 0.0 })
}

#[cfg(test)]
mod alignment_tests {
    use super::*;
    #[test]
    fn overflowing_axes_align_to_top_left_and_fitting_axes_stay_centered() {
        assert_eq!(initial_pan((2400.0, 1800.0), (800.0, 600.0), true, Fit::Original), (800.0, 600.0));
        assert_eq!(initial_pan((400.0, 1800.0), (800.0, 600.0), true, Fit::Custom), (0.0, 600.0));
        assert_eq!(initial_pan((2400.0, 300.0), (800.0, 600.0), true, Fit::Height), (800.0, 0.0));
        assert_eq!(initial_pan((400.0, 300.0), (800.0, 600.0), true, Fit::Original), (0.0, 0.0));
    }
    #[test]
    fn centered_mode_preserves_width_fit_reading_behavior() {
        assert_eq!(initial_pan((2400.0, 1800.0), (800.0, 600.0), false, Fit::Original), (0.0, 0.0));
        assert_eq!(initial_pan((800.0, 1800.0), (800.0, 600.0), false, Fit::Width), (0.0, 600.0));
    }
}
/// Modifiers are evaluated for each wheel event; manual zoom does not change the base policy.
pub fn wheel_action(base: Fit, ctrl: bool, alt: bool) -> WheelAction {
    if ctrl || alt {
        WheelAction::Zoom
    } else if matches!(base, Fit::Original | Fit::Width) {
        WheelAction::Pan
    } else {
        WheelAction::Navigate
    }
}

pub fn scale(mode: Fit, image: (u32, u32), view: (f32, f32), zoom: f32) -> (f32, f32) {
    let sx = view.0 / image.0.max(1) as f32;
    let sy = view.1 / image.1.max(1) as f32;
    let fit = sx.min(sy);
    let s = match mode {
        Fit::Original => 1.0,
        Fit::Large => fit.min(1.0),
        Fit::All => fit,
        Fit::Width => sx,
        Fit::Height => sy,
        Fit::SmallSide => {
            if image.0 < image.1 {
                sx
            } else {
                sy
            }
        }
        Fit::Custom => zoom,
        Fit::Stretch => return (sx, sy),
    };
    (s, s)
}

pub const EXTRA_EXTENSIONS: &[&str] = &[
    "psd", "psb", "xcf", "tga", "dds", "exr", "hdr", "jp2", "j2k", "qoi", "pcx", "pict", "pct", "pbm", "pgm",
    "ppm", "pnm", "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "raf", "orf", "rw2", "srw", "pef", "wmf",
    "emf", "pdf", "eps", "ps", "ai", "dcx",
];

pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| {
            matches!(
                s.to_lowercase().as_str(),
                "jpg"
                    | "jpeg"
                    | "jfif"
                    | "png"
                    | "webp"
                    | "jxl"
                    | "avif"
                    | "gif"
                    | "bmp"
                    | "tif"
                    | "tiff"
                    | "ico"
                    | "heic"
                    | "heif"
                    | "svg"
                    | "svgz"
            ) || EXTRA_EXTENSIONS.contains(&s.to_ascii_lowercase().as_str())
        })
        .unwrap_or(false)
}

/// Scroll half the visible canvas height; a fresh press at the boundary changes page.
pub fn page_step(pan: f32, limit: f32, viewport_height: f32, direction: i32, repeat: bool) -> (f32, bool) {
    let limit = limit.max(0.0);
    let pan = pan.clamp(-limit, limit);
    let at_edge = if direction > 0 { pan <= -limit + 0.01 } else { pan >= limit - 0.01 };
    if at_edge {
        return (pan, !repeat);
    }
    ((pan - direction as f32 * (viewport_height.max(0.0) * 0.5)).clamp(-limit, limit), false)
}

#[cfg(test)]
mod page_tests {
    use super::*;
    #[test]
    fn reaching_edge_requires_another_press() {
        assert_eq!(page_step(0.0, 30.0, 100.0, 1, false), (-30.0, false));
        assert_eq!(page_step(-30.0, 30.0, 100.0, 1, true), (-30.0, false));
        assert_eq!(page_step(-30.0, 30.0, 100.0, 1, false), (-30.0, true));
        assert_eq!(page_step(0.0, 30.0, 100.0, -1, false), (30.0, false));
        assert_eq!(page_step(30.0, 30.0, 100.0, -1, false), (30.0, true));
        assert_eq!(page_step(0.0, 0.0, 100.0, 1, false), (0.0, true));
        assert_eq!(page_step(0.0, 1000.0, 600.0, 1, false), (-300.0, false));
        assert_eq!(page_step(0.0, 1000.0, 1200.0, -1, false), (600.0, false));
    }
}

pub fn shift_delete_cut(shift: bool, control: bool, alt: bool) -> bool {
    shift && !control && !alt
}

pub fn at_folder_end(index: usize, delta: isize, len: usize) -> bool {
    len > 0 && index == len - 1 && delta > 0
}

pub fn next_index(index: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        (index as isize + delta).rem_euclid(len as isize) as usize
    }
}

/// The folder positions to decode ahead around `index` in a folder of `len` files: the next, the
/// previous and, with more than two files, the one after the next. Empty with fewer than two files.
pub fn prefetch_indices(index: usize, len: usize) -> Vec<usize> {
    let mut indices = Vec::new();
    if len > 1 {
        indices.push((index + 1) % len);
        indices.push((index + len - 1) % len);
        if len > 2 {
            indices.push((index + 2) % len);
        }
    }
    indices
}

/// The position to show after the file at `index` was removed and `remaining` files are left: the
/// file that took its place, or the new last file when the last one was removed. `None` when the
/// folder is empty.
pub fn index_after_removal(index: usize, remaining: usize) -> Option<usize> {
    (remaining > 0).then(|| index.min(remaining - 1))
}

/// What the folder's images are ordered by.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum SortKey {
    /// File name with numbers compared by value: photo2 before photo10.
    #[default]
    NaturalName,
    Name,
    Modified,
    Size,
    Extension,
    /// The EXIF date the photo was taken; files without one come last.
    Taken,
}

/// The order of the folder's images.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

/// The EXIF date taken of `path` as "YYYY:MM:DD HH:MM:SS", when it has one.
pub fn date_taken(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()?;
    let field = exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Ascii(values) => values.first().map(|v| String::from_utf8_lossy(v).into_owned()),
        _ => None,
    }
}

/// `files` in the order `sort` asks for.
pub fn sort_files(files: &mut [PathBuf], sort: Sort) {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match sort.key {
        SortKey::NaturalName => files.sort_by_cached_key(|p| natural_key(&name(p))),
        SortKey::Name => files.sort_by_cached_key(|p| name(p).to_lowercase()),
        SortKey::Modified => files.sort_by_cached_key(|p| {
            (std::fs::metadata(p).and_then(|m| m.modified()).ok(), natural_key(&name(p)))
        }),
        SortKey::Size => {
            files.sort_by_cached_key(|p| (std::fs::metadata(p).map(|m| m.len()).ok(), natural_key(&name(p))))
        }
        SortKey::Extension => files.sort_by_cached_key(|p| {
            (p.extension().unwrap_or_default().to_string_lossy().to_lowercase(), natural_key(&name(p)))
        }),
        SortKey::Taken => files.sort_by_cached_key(|p| {
            let taken = date_taken(p);
            (taken.is_none(), taken, natural_key(&name(p)))
        }),
    }
    if sort.descending {
        files.reverse();
    }
}

/// Extensions of files that describe an image beside it, such as photo.xmp or photo.jpg.xmp.
const SIDECARS: &[&str] = &["xmp", "aae", "json", "txt"];

/// The existing sidecar files of `old` and the names they take when the image becomes `new`.
/// Both `photo.xmp` and `photo.jpg.xmp` are recognised; a sidecar whose new name is taken is left.
pub fn sidecar_renames(old: &Path, new: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut renames = Vec::new();
    for extension in SIDECARS {
        for upper in [false, true] {
            let extension = if upper { extension.to_ascii_uppercase() } else { (*extension).to_owned() };
            let candidates = [
                (old.with_extension(&extension), new.with_extension(&extension)),
                (
                    PathBuf::from(format!("{}.{extension}", old.display())),
                    PathBuf::from(format!("{}.{extension}", new.display())),
                ),
            ];
            for (from, to) in candidates {
                if from.is_file()
                    && !to.exists()
                    && !renames.iter().any(|(f, _): &(PathBuf, PathBuf)| *f == from)
                {
                    renames.push((from, to));
                }
            }
        }
    }
    renames
}

pub fn folder_files(path: &Path, sort: Sort) -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(path.parent().unwrap_or(Path::new(".")))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| supported(Path::new(&e.file_name())))
        // The directory entry knows its type without a stat call, except for symbolic links.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || (t.is_symlink() && e.path().is_file())))
        .map(|e| e.path())
        .collect();
    sort_files(&mut files, sort);
    if !files.iter().any(|p| p == path) && path.is_file() {
        files.push(path.to_owned());
    }
    files
}

pub(crate) fn natural_key(s: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in s.to_lowercase().chars().chain(std::iter::once('\0')) {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                let n = digits.trim_start_matches('0');
                out.push_str(&format!("\u{1}{:08}:{}:{}", n.len(), n, digits.len()));
                digits.clear();
            }
            out.push(c);
        }
    }
    out
}

pub fn validate_filename(name: &str) -> crate::error::Result<()> {
    if name.trim().is_empty()
        || name == "."
        || name == ".."
        || name.ends_with([' ', '.'])
        || name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
    {
        return Err(Error::Message("Use a valid file name, without paths or reserved characters."));
    }
    let base = name.split('.').next().unwrap_or("").to_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
    {
        return Err(Error::Message("This name is reserved by Windows."));
    }
    Ok(())
}

#[cfg(test)]
mod sort_tests {
    use super::*;

    #[test]
    fn sorts_by_name_extension_size_and_direction() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: usize| {
            let path = dir.path().join(name);
            std::fs::write(&path, vec![0u8; bytes]).unwrap();
            path
        };
        let files = [write("b10.png", 30), write("b2.jpg", 10), write("A1.png", 20)];
        let order = |sort: Sort| {
            let mut list = files.to_vec();
            sort_files(&mut list, sort);
            list.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(order(Sort::default()), ["A1.png", "b2.jpg", "b10.png"]);
        assert_eq!(order(Sort { key: SortKey::Name, descending: false }), ["A1.png", "b10.png", "b2.jpg"]);
        assert_eq!(order(Sort { key: SortKey::Size, descending: true }), ["b10.png", "A1.png", "b2.jpg"]);
        assert_eq!(
            order(Sort { key: SortKey::Extension, descending: false }),
            ["b2.jpg", "A1.png", "b10.png"]
        );
        assert_eq!(order(Sort { key: SortKey::Taken, descending: false }), ["A1.png", "b2.jpg", "b10.png"]);
    }

    #[test]
    fn sidecars_follow_a_renamed_image() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["photo.jpg", "photo.xmp", "photo.jpg.json", "other.xmp", "new.XMP"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let renames = sidecar_renames(&dir.path().join("photo.jpg"), &dir.path().join("new.jpg"));
        let names: Vec<_> = renames
            .iter()
            .map(|(a, b)| {
                (
                    a.file_name().unwrap().to_string_lossy().into_owned(),
                    b.file_name().unwrap().to_string_lossy().into_owned(),
                )
            })
            .collect();
        assert!(names.contains(&("photo.xmp".into(), "new.xmp".into())));
        assert!(names.contains(&("photo.jpg.json".into(), "new.jpg.json".into())));
        assert_eq!(names.len(), 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_shift_delete_cut_is_permanent_delete_only() {
        assert!(shift_delete_cut(true, false, false));
        assert!(!shift_delete_cut(false, true, false));
        assert!(!shift_delete_cut(true, true, false));
        assert!(!shift_delete_cut(true, false, true));
    }
    #[test]
    fn invert_free_crop_swaps_dimensions_without_exceeding_the_image() {
        let crop = Crop { x: 100, y: 80, w: 200, h: 100 };
        assert_eq!(crop.invert_ratio(600, 400), Crop { x: 150, y: 30, w: 100, h: 200 });

        let odd_width = Crop { w: 201, ..crop };
        assert_eq!(odd_width.invert_ratio(600, 400).invert_ratio(600, 400), odd_width);

        let at_edge = Crop { x: 100, y: 0, w: 200, h: 100 };
        assert_eq!(at_edge.invert_ratio(600, 400), Crop { x: 150, y: 0, w: 100, h: 200 });

        let full_image = Crop::centered(800, 400, None);
        assert_eq!(full_image.invert_ratio(800, 400), Crop { x: 300, y: 0, w: 200, h: 400 });
    }
    #[test]
    fn alt_resize_keeps_center_and_bounds_for_every_handle() {
        for c in [Crop { x: 100, y: 80, w: 200, h: 100 }, Crop { x: 13, y: 17, w: 101, h: 77 }] {
            for handle in 2..=9 {
                for (dx, dy) in [(-1000, -1000), (-25, 15), (25, -15), (1000, 1000)] {
                    for ratio in [None, Some(2.0), Some(9.0 / 16.0)] {
                        let out = c.resize_centered(handle, dx, dy, 600, 400, ratio);
                        assert_eq!(2 * out.x + out.w, 2 * c.x + c.w);
                        assert_eq!(2 * out.y + out.h, 2 * c.y + c.h);
                        assert!(out.w > 0 && out.h > 0 && out.x + out.w <= 600 && out.y + out.h <= 400);
                        if let Some(r) = ratio {
                            // Pixel rounding can differ by one pixel on each axis.
                            assert!((out.w as f32 - out.h as f32 * r).abs() <= 1.0 + r);
                        }
                    }
                }
            }
        }
        let c = Crop { x: 100, y: 100, w: 200, h: 100 };
        assert_eq!(c.resize_centered(6, 25, 0, 600, 400, None), Crop { x: 125, y: 100, w: 150, h: 100 });
        assert_eq!(c.resize_centered(5, 25, 15, 600, 400, None), Crop { x: 75, y: 85, w: 250, h: 130 });
        assert_eq!(Crop::centered(1921, 1081, None), Crop { x: 0, y: 0, w: 1921, h: 1081 });
    }
    #[test]
    fn side_handles_resize_free_and_preserve_ratio() {
        let c = Crop { x: 100, y: 100, w: 200, h: 100 };
        let free = c.resize_side(6, -50, 600, 400, None);
        assert_eq!(free, Crop { x: 50, y: 100, w: 250, h: 100 });
        for side in 6..=9 {
            for delta in [-500, -40, 40, 500] {
                let out = c.resize_side(side, delta, 600, 400, Some(2.0));
                assert!(out.x + out.w <= 600 && out.y + out.h <= 400);
                assert!((out.w as i64 - 2 * out.h as i64).abs() <= 1);
                if side == 6 {
                    assert_eq!(out.x + out.w, c.x + c.w);
                }
                if side == 8 {
                    assert_eq!(out.y + out.h, c.y + c.h);
                }
            }
        }
    }
    #[test]
    fn wheel_zoom_requires_current_modifier_and_release_restores_base_policy() {
        for mode in
            [Fit::Original, Fit::Large, Fit::All, Fit::Stretch, Fit::Width, Fit::Height, Fit::SmallSide]
        {
            let plain = if matches!(mode, Fit::Original | Fit::Width) {
                WheelAction::Pan
            } else {
                WheelAction::Navigate
            };
            assert_eq!(wheel_action(mode, false, false), plain);
            assert_eq!(wheel_action(mode, true, false), WheelAction::Zoom);
            assert_eq!(wheel_action(mode, false, false), plain);
            assert_eq!(wheel_action(mode, false, true), WheelAction::Zoom);
            assert_eq!(wheel_action(mode, false, false), plain);
        }
    }
    #[test]
    fn navigation_wraps_both_ends_and_large_jumps() {
        assert!(at_folder_end(2, 1, 3));
        assert!(at_folder_end(0, 1, 1));
        assert!(!at_folder_end(0, 1, 3));
        assert!(!at_folder_end(2, -1, 3));
        assert!(!at_folder_end(0, 1, 0));
        assert_eq!(next_index(2, 1, 3), 0);
        assert_eq!(next_index(0, -1, 3), 2);
        assert_eq!(next_index(1, 5, 3), 0);
        assert_eq!(next_index(0, 1, 1), 0);
        assert_eq!(next_index(0, 1, 0), 0);
    }
    #[test]
    fn prefetch_wraps_around_and_never_repeats_the_current_file() {
        assert!(prefetch_indices(0, 0).is_empty());
        assert!(prefetch_indices(0, 1).is_empty());
        assert_eq!(prefetch_indices(0, 2), [1, 1]);
        assert_eq!(prefetch_indices(1, 2), [0, 0]);
        assert_eq!(prefetch_indices(0, 3), [1, 2, 2]);
        assert_eq!(prefetch_indices(4, 5), [0, 3, 1]);
        assert_eq!(prefetch_indices(3, 5), [4, 2, 0]);
        assert_eq!(prefetch_indices(0, 10), [1, 9, 2]);
    }
    #[test]
    fn removal_keeps_the_position_and_clamps_to_the_new_last_file() {
        assert_eq!(index_after_removal(0, 0), None);
        assert_eq!(index_after_removal(3, 0), None);
        assert_eq!(index_after_removal(1, 4), Some(1));
        assert_eq!(index_after_removal(0, 1), Some(0));
        assert_eq!(index_after_removal(4, 4), Some(3));
        assert_eq!(index_after_removal(9, 2), Some(1));
    }
    #[test]
    fn crop_keeps_bounds_and_lossless_edges() {
        let c = Crop { x: 19, y: 23, w: 90, h: 80 }.aligned(100, 100, (16, 16));
        assert_eq!(c, Crop { x: 16, y: 16, w: 84, h: 84 });
        assert_eq!(Crop::centered(1920, 1080, Some(9.0 / 16.0)), Crop { x: 656, y: 0, w: 608, h: 1080 });
    }
    #[test]
    fn fit_modes_and_filename_safety() {
        assert_eq!(scale(Fit::Large, (100, 50), (500.0, 500.0), 1.0), (1.0, 1.0));
        assert_eq!(scale(Fit::All, (100, 50), (500.0, 500.0), 1.0), (5.0, 5.0));
        for n in ["../x.jpg", "CON.jpg", "LPT1.png", "bad."] {
            assert!(validate_filename(n).is_err());
        }
        assert!(validate_filename("foto nova.avif").is_ok());
        assert!(natural_key("foto2.jpg") < natural_key("foto10.jpg"));
    }
}

/// Display coordinates are logical points; zoom percentages refer to physical pixels.
pub fn display_scale(
    mode: Fit,
    image: (u32, u32),
    view: (f32, f32),
    zoom: f32,
    pixels_per_point: f32,
) -> (f32, f32) {
    let density = pixels_per_point.max(0.1);
    let (sx, sy) = scale(mode, image, (view.0 * density, view.1 * density), zoom);
    (sx / density, sy / density)
}
#[cfg(test)]
mod display_tests {
    use super::*;
    #[test]
    fn original_size_is_one_physical_pixel_at_any_dpi() {
        for density in [1., 1.25, 1.5, 2.] {
            let (sx, sy) = display_scale(Fit::Original, (1000, 30000), (900., 700.), 1., density);
            assert!((sx * density - 1.).abs() < 0.0001);
            assert!((sy * density - 1.).abs() < 0.0001);
        }
    }
}

/// Keep the displayed image point beneath the pointer fixed, within panning bounds.
/// Coordinates are in the rotated display plane, so this also handles stretched views.
pub fn anchored_zoom_pan(
    pointer: (f32, f32),
    old_min: (f32, f32),
    old_size: (f32, f32),
    new_size: (f32, f32),
    center: (f32, f32),
    view: (f32, f32),
) -> (f32, f32) {
    fn axis(pointer: f32, old_min: f32, old_size: f32, new_size: f32, center: f32, view: f32) -> f32 {
        let relative = (pointer - old_min) / old_size.max(0.001);
        let limit = ((new_size - view) * 0.5).max(0.0);
        (pointer + (0.5 - relative) * new_size - center).clamp(-limit, limit)
    }
    (
        axis(pointer.0, old_min.0, old_size.0, new_size.0, center.0, view.0),
        axis(pointer.1, old_min.1, old_size.1, new_size.1, center.1, view.1),
    )
}
#[cfg(test)]
mod anchored_zoom_tests {
    use super::*;
    #[test]
    fn pointer_stays_on_same_point_even_with_different_axis_scales() {
        let pointer = (300.0, 250.0);
        let old_min = (-200.0, -150.0);
        let old_size = (1600.0, 1200.0);
        let new_size = (2000.0, 1800.0);
        let center = (400.0, 300.0);
        let pan = anchored_zoom_pan(pointer, old_min, old_size, new_size, center, (800.0, 600.0));
        let new_min = (center.0 + pan.0 - new_size.0 / 2.0, center.1 + pan.1 - new_size.1 / 2.0);
        assert!(
            ((pointer.0 - new_min.0) / new_size.0 - (pointer.0 - old_min.0) / old_size.0).abs() < 0.00001
        );
        assert!(
            ((pointer.1 - new_min.1) / new_size.1 - (pointer.1 - old_min.1) / old_size.1).abs() < 0.00001
        );
    }
    #[test]
    fn shrinking_respects_edges_and_centers_small_images() {
        assert_eq!(
            anchored_zoom_pan(
                (0.0, 0.0),
                (0.0, 0.0),
                (800.0, 600.0),
                (400.0, 300.0),
                (400.0, 300.0),
                (800.0, 600.0)
            ),
            (0.0, 0.0)
        );
        assert_eq!(
            anchored_zoom_pan(
                (800.0, 600.0),
                (-200.0, -150.0),
                (1600.0, 1200.0),
                (1000.0, 800.0),
                (400.0, 300.0),
                (800.0, 600.0)
            ),
            (100.0, 100.0)
        );
    }
}
