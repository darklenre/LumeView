use crate::{backend, error::Error, model};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resize {
    /// Width and height; with the flag, a box the image fits in with its proportions.
    Pixels(u32, u32, bool),
    Percent(f64),
    /// The longer side, in pixels.
    LongSide(u32),
    /// The shorter side, in pixels.
    ShortSide(u32),
    /// The total size in megapixels.
    Megapixels(f64),
}

impl Resize {
    /// The output size for an image of `w`×`h`; `None` when the resize is invalid.
    pub fn size(self, w: u32, h: u32) -> Option<(u32, u32)> {
        let scale = |factor: f64| {
            (factor.is_finite() && factor > 0.0).then(|| {
                (((w as f64 * factor).round() as u32).max(1), ((h as f64 * factor).round() as u32).max(1))
            })
        };
        let size = match self {
            Resize::Pixels(width, height, true) => {
                scale((width as f64 / w as f64).min(height as f64 / h as f64))
                    .map(|(a, b)| (a.min(width), b.min(height)))
            }
            Resize::Pixels(width, height, false) => Some((width, height)),
            Resize::Percent(percent) => {
                (percent > 0.0 && percent <= 1000.0).then(|| scale(percent / 100.0)).flatten()
            }
            Resize::LongSide(side) => scale(side as f64 / w.max(h) as f64),
            Resize::ShortSide(side) => scale(side as f64 / w.min(h) as f64),
            Resize::Megapixels(mp) => scale((mp * 1e6 / (w as f64 * h as f64)).sqrt()),
        }?;
        let valid = size.0 > 0
            && size.1 > 0
            && size.0 <= 30000
            && size.1 <= 30000
            && u64::from(size.0) * u64::from(size.1) <= 100_000_000;
        valid.then_some(size)
    }
}

/// Output names built from a pattern: `$N` the original name, `#` digits of the counter (as
/// many as there are), `$E` the date taken (YYYYMMDD_HHMMSS), `$D` today (YYYY-MM-DD); then the
/// text replacements.
#[derive(Clone, Debug, PartialEq)]
pub struct Naming {
    pub pattern: String,
    pub start: u64,
    pub step: u64,
    pub replacements: Vec<(String, String)>,
}

impl Naming {
    /// The name of the `index`th file, `source`, with `extension`.
    pub fn filename(&self, index: usize, source: &Path, extension: &str) -> backend::Result<String> {
        let invalid = || Error::Message("Invalid name or numbering.");
        let number = (index as u64)
            .checked_mul(self.step)
            .and_then(|n| n.checked_add(self.start))
            .ok_or_else(invalid)?;
        let original = source.file_stem().unwrap_or_default().to_string_lossy();
        let mut name = String::new();
        let mut chars = self.pattern.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '#' => {
                    let mut digits = 1;
                    while chars.peek() == Some(&'#') {
                        chars.next();
                        digits += 1;
                    }
                    name.push_str(&format!("{number:0digits$}"));
                }
                '$' => match chars.peek().copied() {
                    Some('N') => {
                        chars.next();
                        name.push_str(&original);
                    }
                    Some('E') => {
                        chars.next();
                        let taken = model::date_taken(source).unwrap_or_default();
                        name.push_str(&taken.replace(':', "").replace(' ', "_"));
                    }
                    Some('D') => {
                        chars.next();
                        name.push_str(&chrono::Local::now().format("%Y-%m-%d").to_string());
                    }
                    _ => name.push('$'),
                },
                other => name.push(other),
            }
        }
        for (find, replace) in &self.replacements {
            if !find.is_empty() {
                name = name.replace(find.as_str(), replace);
            }
        }
        if name.trim().is_empty() {
            return Err(invalid());
        }
        let name = format!("{name}.{extension}");
        model::validate_filename(&name)?;
        Ok(name)
    }
}

/// `pixels` resized by `resize`; without `enlarge`, an image already smaller stays as it is.
pub fn resized(
    pixels: &image::RgbaImage,
    resize: Resize,
    enlarge: bool,
) -> backend::Result<image::RgbaImage> {
    let (w, h) = pixels.dimensions();
    let (tw, th) = resize.size(w, h).ok_or(Error::Message("Invalid size."))?;
    if !enlarge && tw >= w && th >= h {
        return Ok(pixels.clone());
    }
    Ok(image::imageops::resize(pixels, tw, th, image::imageops::FilterType::Lanczos3))
}

/// The files listed in a text file, one path per line; relative paths are taken from its folder.
pub fn read_list(list: &Path) -> backend::Result<Vec<PathBuf>> {
    let text = std::fs::read_to_string(list)?;
    let base = list.parent().unwrap_or(Path::new("."));
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| base.join(line))
        .filter(|path| model::supported(path))
        .collect())
}

/// The supported images in `folder`, and in its subfolders with `recursive`, in natural order.
pub fn images_in(folder: &Path, recursive: bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if recursive {
                    pending.push(path);
                }
            } else if model::supported(&path) {
                found.push(path);
            }
        }
    }
    found.sort_by_cached_key(|p| model::natural_key(&p.to_string_lossy()));
    found
}

pub fn rename_file(source: &Path, name: &str) -> backend::Result<PathBuf> {
    model::validate_filename(name)?;
    let target = source.parent().unwrap_or(Path::new(".")).join(name);
    if source == target {
        return Ok(target);
    }
    crate::platform::move_file_no_clobber(source, &target)?;
    Ok(target)
}
/// What a batch does when an output file already exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Existing {
    /// Write the new file under a numbered name.
    #[default]
    Number,
    Replace,
    /// Ask for each file, with answers that also apply to the rest.
    Ask,
}

/// The answer to a question about replacing a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    YesToAll,
    No,
    NoToAll,
    Cancel,
}

/// The deepest folder that holds every file of `files`, directly or in its subfolders.
pub fn common_folder(files: &[PathBuf]) -> Option<PathBuf> {
    let mut folders = files.iter().filter_map(|f| f.parent());
    let mut common = folders.next()?.to_path_buf();
    for folder in folders {
        while !folder.starts_with(&common) {
            common = common.parent()?.to_path_buf();
        }
    }
    Some(common)
}

/// The folder for the output of `source`: `dest` itself, or with `base` the subfolder of `dest`
/// that matches the one of `source` under `base`.
pub fn output_folder(dest: &Path, base: Option<&Path>, source: &Path) -> PathBuf {
    let parent = source.parent().unwrap_or(Path::new(""));
    match base.and_then(|base| parent.strip_prefix(base).ok()) {
        Some(relative) => dest.join(relative),
        None => dest.to_path_buf(),
    }
}

/// `filename` with the number of page `page` (from 0) of `pages` added to its stem.
pub fn page_filename(filename: &str, page: usize, pages: usize) -> String {
    let path = Path::new(filename);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let digits = pages.to_string().len().max(3);
    match path.extension() {
        Some(extension) => format!("{stem}_page{:0digits$}.{}", page + 1, extension.to_string_lossy()),
        None => format!("{stem}_page{:0digits$}", page + 1),
    }
}

/// An image edit applied to every file of a batch.
pub type Edit = std::sync::Arc<dyn Fn(&image::RgbaImage, &Path) -> image::RgbaImage + Send + Sync>;

pub fn export_resized_original(
    pixels: &image::RgbaImage,
    source: &Path,
    target: &Path,
    quality: u8,
    overwrite: bool,
) -> backend::Result<()> {
    let temporary = crate::publish::stage_in(target.parent().unwrap_or(Path::new(".")), "")?;
    std::fs::copy(source, temporary.path())?;
    // Inspect the original signature and reject animation/multipage flattening.
    crate::image_details::save_original(pixels, temporary.path(), quality)?;
    let collision =
        if overwrite { crate::publish::Collision::Replace } else { crate::publish::Collision::Refuse };
    crate::publish::publish(temporary, target, collision)
}
/// Converts to `format`; another file is replaced only with `overwrite`, also when preserving
/// the AI parameters.
pub fn export_converted(
    pixels: &image::RgbaImage,
    source: &Path,
    target: &Path,
    format: backend::Format,
    encoding: &backend::Encoding,
    preserve_ai: bool,
    overwrite: bool,
) -> backend::Result<()> {
    if preserve_ai && matches!(format, backend::Format::Webp | backend::Format::Jxl) {
        if let Some(prompt) = crate::ai_webp::read_prompt(source)? {
            return crate::ai_webp::export(pixels, target, &prompt, format, encoding.quality, overwrite);
        }
    }
    if overwrite {
        backend::export_with(pixels, target, format, encoding)
    } else {
        backend::export_new_with(pixels, target, format, encoding)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    #[test]
    fn output_folders_mirror_the_source_tree() {
        let files: Vec<PathBuf> =
            ["/a/b/x.jpg", "/a/b/c/y.jpg", "/a/d/z.jpg"].iter().map(PathBuf::from).collect();
        assert_eq!(common_folder(&files), Some(PathBuf::from("/a")));
        assert_eq!(common_folder(&files[..2]), Some(PathBuf::from("/a/b")));
        assert_eq!(common_folder(&[]), None);
        let base = Path::new("/a");
        assert_eq!(output_folder(Path::new("/out"), Some(base), &files[1]), Path::new("/out/b/c"));
        assert_eq!(output_folder(Path::new("/out"), None, &files[1]), Path::new("/out"));
        assert_eq!(output_folder(Path::new("/out"), Some(base), Path::new("/e/w.jpg")), Path::new("/out"));
        assert_eq!(page_filename("scan.png", 0, 12), "scan_page001.png");
        assert_eq!(page_filename("scan.png", 11, 1200), "scan_page0012.png");
    }
    #[test]
    fn batch_preserves_png_prompt_when_selected_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.png");
        let pixels = image::RgbaImage::from_pixel(32, 24, image::Rgba([30, 100, 200, 255]));
        pixels.save(&source).unwrap();
        let mut png = std::fs::read(&source).unwrap();
        let text = "ação, 猫 🐱\nSteps: 20, Seed: 123";
        let data = [b"parameters\0".as_slice(), text.as_bytes()].concat();
        // UTF-8 iTXt: keyword, compression flag/method, language, translated key.
        let data = [b"parameters\0\0\0\0\0".as_slice(), &data[11..]].concat();
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        chunk.extend(b"iTXt");
        chunk.extend(data);
        let mut crc = 0xffff_ffffu32;
        for byte in &chunk[4..] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb8_8320 } else { 0 };
            }
        }
        chunk.extend((!crc).to_be_bytes());
        png.splice(png.len() - 12..png.len() - 12, chunk);
        std::fs::write(&source, &png).unwrap();
        assert_eq!(crate::ai_webp::read_prompt(&source).unwrap().unwrap(), text);
        let resized = resized(&backend::load(&source).unwrap().pixels, Resize::Percent(50.0), true).unwrap();
        for format in [backend::Format::Webp, backend::Format::Jxl] {
            let with = dir.path().join(format!("with.{}", format.ext()));
            let without = dir.path().join(format!("without.{}", format.ext()));
            export_converted(
                &resized,
                &source,
                &with,
                format,
                &backend::Encoding::with_quality(80),
                true,
                false,
            )
            .unwrap();
            export_converted(
                &resized,
                &source,
                &without,
                format,
                &backend::Encoding::with_quality(80),
                false,
                false,
            )
            .unwrap();
            let decoded = backend::load(&with).unwrap();
            assert_eq!(decoded.pixels.dimensions(), (16, 12));
            assert_eq!(decoded.pixels, backend::load(&without).unwrap().pixels);
            assert_eq!(crate::ai_webp::read_prompt(&with).unwrap().unwrap(), text);
            assert!(crate::ai_webp::read_prompt(&without).unwrap().is_none());
            let saved = std::fs::read(&with).unwrap();
            assert!(export_converted(
                &resized,
                &source,
                &with,
                format,
                &backend::Encoding::with_quality(80),
                true,
                false
            )
            .is_err());
            assert_eq!(std::fs::read(with).unwrap(), saved);
        }
        assert_eq!(std::fs::read(source).unwrap(), png);
    }
    #[test]
    fn webp_batch_without_prompt_still_converts() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("plain.png");
        let pixels = image::RgbaImage::new(8, 8);
        pixels.save(&source).unwrap();
        let target = dir.path().join("plain.webp");
        export_converted(
            &pixels,
            &source,
            &target,
            backend::Format::Webp,
            &backend::Encoding::with_quality(80),
            true,
            false,
        )
        .unwrap();
        assert!(crate::ai_webp::read_prompt(&target).unwrap().is_none());
        assert_eq!(image::open(target).unwrap().dimensions(), (8, 8));
    }
    #[test]
    fn resize_keeps_format_and_preserves_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.png");
        image::RgbaImage::new(40, 20).save(&source).unwrap();
        let original = std::fs::read(&source).unwrap();
        let output = dir.path().join("resized.png");
        let pixels = image::RgbaImage::new(20, 10);
        export_resized_original(&pixels, &source, &output, 80, false).unwrap();
        assert_eq!(image::open(&output).unwrap().dimensions(), (20, 10));
        assert_eq!(image::guess_format(&std::fs::read(&output).unwrap()).unwrap(), image::ImageFormat::Png);
        assert_eq!(std::fs::read(&source).unwrap(), original);
        let existing = std::fs::read(&output).unwrap();
        assert!(export_resized_original(&pixels, &source, &output, 80, false).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), existing);
    }
    #[test]
    fn numbering_percentage_and_collision() {
        let naming = Naming { pattern: "wallpaper_###".into(), start: 8, step: 1, replacements: vec![] };
        let source = Path::new("/x/photo one.png");
        assert_eq!(naming.filename(0, source, "jpg").unwrap(), "wallpaper_008.jpg");
        assert_eq!(naming.filename(2, source, "png").unwrap(), "wallpaper_010.png");
        let pattern = Naming {
            pattern: "$N-#".into(),
            start: 1,
            step: 10,
            replacements: vec![(" ".into(), "_".into()), (String::new(), "x".into())],
        };
        assert_eq!(pattern.filename(2, source, "jpg").unwrap(), "photo_one-21.jpg");
        assert!(Naming { pattern: "a/b".into(), start: 0, step: 1, replacements: vec![] }
            .filename(0, source, "jpg")
            .is_err());
        let image = image::RgbaImage::new(400, 200);
        assert_eq!(resized(&image, Resize::Percent(50.0), true).unwrap().dimensions(), (200, 100));
        assert!(resized(&image, Resize::Percent(0.0), true).is_err());
        assert_eq!(Resize::LongSide(100).size(400, 200), Some((100, 50)));
        assert_eq!(Resize::ShortSide(100).size(400, 200), Some((200, 100)));
        assert_eq!(Resize::Megapixels(0.02).size(400, 200), Some((200, 100)));
        assert_eq!(Resize::Pixels(1000, 1000, true).size(400, 200), Some((1000, 500)));
        assert_eq!(resized(&image, Resize::LongSide(800), false).unwrap().dimensions(), (400, 200));
        assert_eq!(resized(&image, Resize::LongSide(800), true).unwrap().dimensions(), (800, 400));
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("old.jpg");
        std::fs::write(&source, b"original").unwrap();
        std::fs::write(dir.path().join("existing.jpg"), b"other").unwrap();
        assert!(rename_file(&source, "existing.jpg").is_err());
        assert_eq!(std::fs::read(&source).unwrap(), b"original");
        let result = rename_file(&source, "new.jpg").unwrap();
        assert_eq!(std::fs::read(result).unwrap(), b"original");
        assert!(!source.exists());
    }
}
