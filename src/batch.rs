use crate::{backend, model};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub enum Resize {
    Pixels(u32, u32, bool),
    Percent(f64),
}
#[derive(Clone)]
pub struct Naming {
    pub base: String,
    pub digits: usize,
    pub start: u64,
}
impl Naming {
    pub fn filename(&self, index: usize, extension: &str) -> backend::Result<String> {
        if !(1..=12).contains(&self.digits) || self.base.trim().is_empty() {
            return Err("Nome ou numeração inválidos.".into());
        }
        let number = self.start.checked_add(index as u64).ok_or("Nome ou numeração inválidos.")?;
        let name = format!("{}{:0width$}.{}", self.base, number, extension, width = self.digits);
        model::validate_filename(&name)?;
        Ok(name)
    }
}
pub fn resized(pixels: &image::RgbaImage, resize: Resize) -> backend::Result<image::RgbaImage> {
    match resize {
        Resize::Pixels(w, h, p) => backend::batch_resize(pixels, w, h, p),
        Resize::Percent(percent) => {
            if !percent.is_finite() || percent <= 0.0 || percent > 1000.0 {
                return Err("Porcentagem inválida.".into());
            }
            let w = (pixels.width() as f64 * percent / 100.0).round().max(1.0) as u32;
            let h = (pixels.height() as f64 * percent / 100.0).round().max(1.0) as u32;
            backend::batch_resize(pixels, w, h, false)
        }
    }
}
pub fn rename_file(source: &Path, name: &str) -> backend::Result<PathBuf> {
    model::validate_filename(name)?;
    let target = source.parent().unwrap_or(Path::new(".")).join(name);
    if source == target {
        return Ok(target);
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let from: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let to: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        // Unlike std::fs::rename, MoveFileW refuses to overwrite an existing file.
        if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        return Ok(target);
    }
    #[cfg(not(windows))]
    {
        // Publish a byte-identical copy without replacing any existing destination.
        let temporary = tempfile::NamedTempFile::new_in(source.parent().unwrap_or(Path::new(".")))
            .map_err(|e| e.to_string())?;
        std::fs::copy(source, temporary.path()).map_err(|e| e.to_string())?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        let permissions = backend::replaced_permissions(source);
        temporary.persist_noclobber(&target).map_err(|e| e.error.to_string())?;
        backend::publish_permissions(&target, permissions);
        std::fs::remove_file(source).map_err(|e| e.to_string())?;
        Ok(target)
    }
}
pub fn export_resized_original(
    pixels: &image::RgbaImage,
    source: &Path,
    target: &Path,
    quality: u8,
) -> backend::Result<()> {
    let temporary = tempfile::NamedTempFile::new_in(target.parent().unwrap_or(Path::new(".")))
        .map_err(|e| e.to_string())?
        .into_temp_path();
    std::fs::copy(source, &temporary).map_err(|e| e.to_string())?;
    // Inspect the original signature and reject animation/multipage flattening.
    crate::image_details::save_original(pixels, &temporary, quality)?;
    temporary.persist_noclobber(target).map_err(|e| e.error.to_string())?;
    backend::publish_permissions(target, None);
    Ok(())
}
/// Conversion never overwrites another file, including when preserving EXIF.
pub fn export_converted(
    pixels: &image::RgbaImage,
    source: &Path,
    target: &Path,
    format: backend::Format,
    quality: u8,
    preserve_ai: bool,
) -> backend::Result<()> {
    if preserve_ai && matches!(format, backend::Format::Webp | backend::Format::Jxl) {
        if let Some(prompt) = crate::ai_webp::read_prompt(source)? {
            return crate::ai_webp::export(pixels, target, &prompt, format, quality, false);
        }
    }
    backend::export_new(pixels, target, format, quality)
}
#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;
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
        let resized = resized(&backend::load(&source).unwrap().pixels, Resize::Percent(50.0)).unwrap();
        for format in [backend::Format::Webp, backend::Format::Jxl] {
            let with = dir.path().join(format!("with.{}", format.ext()));
            let without = dir.path().join(format!("without.{}", format.ext()));
            export_converted(&resized, &source, &with, format, 80, true).unwrap();
            export_converted(&resized, &source, &without, format, 80, false).unwrap();
            let decoded = backend::load(&with).unwrap();
            assert_eq!(decoded.pixels.dimensions(), (16, 12));
            assert_eq!(decoded.pixels, backend::load(&without).unwrap().pixels);
            assert_eq!(crate::ai_webp::read_prompt(&with).unwrap().unwrap(), text);
            assert!(crate::ai_webp::read_prompt(&without).unwrap().is_none());
            let saved = std::fs::read(&with).unwrap();
            assert!(export_converted(&resized, &source, &with, format, 80, true).is_err());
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
        export_converted(&pixels, &source, &target, backend::Format::Webp, 80, true).unwrap();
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
        export_resized_original(&pixels, &source, &output, 80).unwrap();
        assert_eq!(image::open(&output).unwrap().dimensions(), (20, 10));
        assert_eq!(image::guess_format(&std::fs::read(&output).unwrap()).unwrap(), image::ImageFormat::Png);
        assert_eq!(std::fs::read(&source).unwrap(), original);
        let existing = std::fs::read(&output).unwrap();
        assert!(export_resized_original(&pixels, &source, &output, 80).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), existing);
    }
    #[test]
    fn numbering_percentage_and_collision() {
        let naming = Naming { base: "wallpaper_".into(), digits: 3, start: 8 };
        assert_eq!(naming.filename(0, "jpg").unwrap(), "wallpaper_008.jpg");
        assert_eq!(naming.filename(2, "png").unwrap(), "wallpaper_010.png");
        let image = image::RgbaImage::new(400, 200);
        assert_eq!(resized(&image, Resize::Percent(50.0)).unwrap().dimensions(), (200, 100));
        assert!(resized(&image, Resize::Percent(0.0)).is_err());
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
