use crate::backend::{self, Error};
use std::path::Path;
pub fn information(path: Option<&Path>, pixels: &image::RgbaImage) -> backend::Result<Vec<(String, String)>> {
    let mut rows = vec![
        ("Dimensions".into(), format!("{} × {} px", pixels.width(), pixels.height())),
        ("Transparency".into(), if pixels.pixels().any(|p| p[3] < 255) { "Yes" } else { "No" }.into()),
    ];
    if let Some(path) = path {
        rows.insert(0, ("File".into(), path.display().to_string()));
        let meta = std::fs::metadata(path)?;
        rows.push((
            "Size".into(),
            format!("{} bytes ({:.2} MiB)", meta.len(), meta.len() as f64 / 1048576.0),
        ));
        let data = std::fs::read(path)?;
        let format = image::guess_format(&data).map(|f| format!("{f:?}")).unwrap_or_else(|_| {
            backend::command("magick")
                .args(["identify", "-format", "%m"])
                .arg(path)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_else(|| "Desconhecido".into())
        });
        rows.push(("Actual format".into(), format));
        if let Some(quality) = crate::jpeg_meta::estimate_quality(&data) {
            rows.push(("JPEG quality (estimated)".into(), quality.to_string()));
        }
        for (key, text) in crate::generation::png_text(&data) {
            let label = if matches!(key.as_str(), "parameters" | "prompt" | "workflow") {
                format!("AI generation · {key}")
            } else {
                format!("PNG · {key}")
            };
            rows.push((label, text));
        }
        if let Some(exif) = crate::generation::exif_from_image(&data) {
            for field in exif.fields() {
                rows.push((
                    format!("EXIF · {}", field.tag),
                    if field.tag == exif::Tag::UserComment {
                        if let exif::Value::Undefined(bytes, _) | exif::Value::Byte(bytes) = &field.value {
                            crate::generation::user_comment(bytes)
                        } else {
                            field.display_value().with_unit(&exif).to_string()
                        }
                    } else {
                        field.display_value().with_unit(&exif).to_string()
                    },
                ));
            }
        }
    } else {
        rows.push(("Source".into(), "In-memory document".into()));
    }
    Ok(rows)
}
/// Save using the real source format, rejecting animation/multipage data.
pub fn save_original(pixels: &image::RgbaImage, path: &Path, quality: u8) -> backend::Result<()> {
    let original = std::fs::read(path)?;
    let output = backend::command("magick").args(["identify", "-format", "%m|%n\n"]).arg(path).output()?;
    if !output.status.success() {
        return Err(Error::Message("Could not identify the original format."));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<_> = text.lines().collect();
    if lines.len() != 1 {
        return Err(Error::Message(
            "Saving to the original is not available for animated or multipage images. Export a copy.",
        ));
    }
    let (coder, count) = lines[0].split_once('|').ok_or(Error::Message("Invalid original format"))?;
    if count != "1"
        || !matches!(
            coder,
            "JPEG" | "PNG" | "WEBP" | "AVIF" | "HEIC" | "BMP" | "TIFF" | "GIF" | "ICO" | "JXL"
        )
    {
        return Err(Error::Message("Saving is not available for the original format. Export a copy."));
    }
    let input = tempfile::Builder::new().suffix(".png").tempfile()?;
    pixels.save_with_format(input.path(), image::ImageFormat::Png)?;
    let temp = crate::publish::stage_in(path.parent().unwrap_or(Path::new(".")), "")?;
    let mut cmd = backend::command("magick");
    cmd.arg(input.path());
    if coder == "JPEG" {
        cmd.args(["-background", "white", "-alpha", "remove", "-alpha", "off"]);
    }
    backend::encoding_options(&mut cmd, coder, quality);
    cmd.arg(format!("{coder}:{}", temp.path().display()));
    let result = cmd.output()?;
    if !result.status.success() {
        return Err(Error::ToolFailed {
            tool: cmd.get_program().to_string_lossy().into_owned(),
            stderr: String::from_utf8_lossy(&result.stderr).chars().take(1000).collect(),
        });
    }
    if std::fs::read(path)? != original {
        return Err(Error::Message("The file was changed by another program. The original was preserved."));
    }
    crate::publish::publish(temp, path, crate::publish::Collision::Replace)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saving_an_animation_preserves_original_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("animation.gif");
        let pixels = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        {
            let file = std::fs::File::create(&path).unwrap();
            let mut encoder = image::codecs::gif::GifEncoder::new(file);
            encoder.encode_frame(image::Frame::new(pixels.clone())).unwrap();
            encoder.encode_frame(image::Frame::new(pixels.clone())).unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        assert!(save_original(&pixels, &path, 80).is_err());
        assert_eq!(std::fs::read(path).unwrap(), before);
    }
    #[test]
    fn save_uses_signature_not_extension_and_information_reports_alpha() {
        let temp = tempfile::tempdir().unwrap();
        let p = temp.path().join("renamed.jpg");
        let mut pixels = image::RgbaImage::from_pixel(10, 12, image::Rgba([20, 40, 60, 128]));
        pixels.save_with_format(&p, image::ImageFormat::Png).unwrap();
        pixels.put_pixel(0, 0, image::Rgba([255, 0, 0, 64]));
        save_original(&pixels, &p, 80).unwrap();
        assert_eq!(image::guess_format(&std::fs::read(&p).unwrap()).unwrap(), image::ImageFormat::Png);
        let decoded = backend::load(&p).unwrap();
        assert_eq!(decoded.pixels.get_pixel(0, 0).0, [255, 0, 0, 64]);
        let info = information(Some(&p), &decoded.pixels).unwrap();
        assert!(info.iter().any(|(k, v)| k == "Actual format" && v == "Png"));
        assert!(info.iter().any(|(k, v)| k == "Transparency" && v == "Yes"));
    }
}
