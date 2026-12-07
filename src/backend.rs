use crate::model::Crop;
use crate::publish::{publish, publish_numbered, stage_in, Collision};
use image::{ImageDecoder, RgbaImage};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

pub use crate::error::{Error, Result};

pub fn tool(name: &str) -> PathBuf {
    let env_name = format!("LUMEVIEW_{}", name.to_uppercase());
    if let Some(path) = std::env::var_os(env_name) {
        return path.into();
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let filename = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    for base in [exe.parent().unwrap_or(Path::new(".")).to_owned(), PathBuf::from(env!("CARGO_MANIFEST_DIR"))]
    {
        for relative in [format!("tools/{name}/{filename}"), format!("tools/{filename}")] {
            let p = base.join(relative);
            if p.is_file() {
                return p;
            }
        }
        if name == "magick" {
            let p = base.join("tools/imagemagick").join(&filename);
            if p.is_file() {
                return p;
            }
        }
    }
    filename.into()
}

pub(crate) fn command(name: &str) -> Command {
    let mut c = Command::new(tool(name));
    crate::platform::hide_console(&mut c);
    c
}

/// Runs `c` and returns its output. A failed run shows the first 1500 characters of its error
/// output.
pub(crate) fn checked(c: &mut Command) -> Result<Vec<u8>> {
    let tool = |c: &Command| c.get_program().to_string_lossy().into_owned();
    let o = c.output().map_err(|source| Error::ToolMissing { tool: tool(c), source })?;
    if !o.status.success() {
        return Err(Error::ToolFailed {
            tool: tool(c),
            stderr: String::from_utf8_lossy(&o.stderr).chars().take(1500).collect(),
        });
    }
    Ok(o.stdout)
}

#[derive(Clone)]
pub struct Loaded {
    pub pixels: Arc<RgbaImage>,
    pub jpeg: Option<JpegInfo>,
}

pub fn load(path: &Path) -> Result<Loaded> {
    if let Some(r) = crate::comic::load(path) {
        return r;
    }
    load_disk(path)
}
pub(crate) fn load_disk(path: &Path) -> Result<Loaded> {
    let data = std::fs::read(path)?;
    let jpeg = if data.starts_with(&[0xff, 0xd8]) { jpeg_info(&data).ok() } else { None };
    let format = image::guess_format(&data).ok();
    if matches!(
        format,
        Some(
            image::ImageFormat::Jpeg
                | image::ImageFormat::WebP
                | image::ImageFormat::Png
                | image::ImageFormat::Gif
                | image::ImageFormat::Bmp
                | image::ImageFormat::Tiff
                | image::ImageFormat::Ico
        )
    ) {
        return load_native(&data, jpeg);
    }
    load_magick(path, jpeg)
}

fn load_native(data: &[u8], jpeg: Option<JpegInfo>) -> Result<Loaded> {
    let mut decoder =
        image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let icc = decoder.icc_profile()?;
    let decoded = image::DynamicImage::from_decoder(decoder)?;
    let mut pixels = crate::pixels::orient(crate::pixels::to_rgba(decoded), orientation);
    if let Some(icc) = icc {
        // Profiles are handled in-process; ordinary JPEG/WebP never spawn ImageMagick.
        if let Ok(profile) = moxcms::ColorProfile::new_from_slice(&icc) {
            if profile.color_space == moxcms::DataColorSpace::Rgb {
                if let Ok(transform) = profile.create_transform_8bit(
                    moxcms::Layout::Rgba,
                    &moxcms::ColorProfile::new_srgb(),
                    moxcms::Layout::Rgba,
                    moxcms::TransformOptions::default(),
                ) {
                    pixels = crate::pixels::transform(&pixels, transform.as_ref())
                        .map_err(|error| Error::Other(error.to_string()))?;
                }
            }
        }
    }
    Ok(Loaded { pixels: Arc::new(pixels), jpeg })
}

/// Document formats that ImageMagick renders through Ghostscript, at a fixed resolution.
pub const VECTOR_EXTENSIONS: &[&str] = &["pdf", "eps", "ps", "ai"];

/// Dots per inch at which vector documents are rendered.
pub(crate) const VECTOR_DPI: &str = "150";

pub(crate) fn is_vector(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VECTOR_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn load_magick(path: &Path, jpeg: Option<JpegInfo>) -> Result<Loaded> {
    load_magick_page(path, jpeg, 0)
}

/// Page `page` (from 0) of a file decoded by ImageMagick.
pub fn load_magick_page(path: &Path, jpeg: Option<JpegInfo>, page: usize) -> Result<Loaded> {
    // Fallback only for formats without a native decoder, notably AVIF/HEIC.
    // ImageMagick emits raw RGBA, so no PNG encode/decode round trip is needed.
    let path = std::path::absolute(path)?;
    let source = format!("{}[{page}]", path.to_string_lossy());
    let mut command = command("magick");
    command.args(["-limit", "memory", "512MiB", "-limit", "map", "1GiB"]);
    if is_vector(&path) {
        command.args(["-density", VECTOR_DPI, "-background", "white"]);
    }
    let raw = checked(command.arg(source).args([
        "-auto-orient",
        "-colorspace",
        "sRGB",
        "-depth",
        "8",
        "-format",
        "%w %h\n",
        "-write",
        "info:-",
        "rgba:-",
    ]))?;
    let newline = raw.iter().position(|b| *b == b'\n').ok_or(Error::Message("Missing dimensions"))?;
    let header = String::from_utf8_lossy(&raw[..newline]);
    let dims: Vec<u32> = header.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    if dims.len() != 2 {
        return Err(Error::Message("Invalid dimensions"));
    }
    let pixels = RgbaImage::from_raw(dims[0], dims[1], raw[newline + 1..].to_vec())
        .ok_or(Error::Message("Invalid RGBA data"))?;
    Ok(Loaded { pixels: Arc::new(pixels), jpeg })
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Jpeg,
    Webp,
    Png,
    Jxl,
    Avif,
    Gif,
    Bmp,
    Tiff,
    Ico,
    Tga,
    Pnm,
    Jp2,
    Pdf,
}
impl Format {
    /// Every format that images can be saved in, in the order of the Save dialog.
    pub const ALL: [Format; 13] = [
        Format::Jpeg,
        Format::Png,
        Format::Webp,
        Format::Jxl,
        Format::Avif,
        Format::Gif,
        Format::Tiff,
        Format::Bmp,
        Format::Ico,
        Format::Tga,
        Format::Pnm,
        Format::Jp2,
        Format::Pdf,
    ];
    pub fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Png => "png",
            Self::Jxl => "jxl",
            Self::Avif => "avif",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Tiff => "tif",
            Self::Ico => "ico",
            Self::Tga => "tga",
            Self::Pnm => "ppm",
            Self::Jp2 => "jp2",
            Self::Pdf => "pdf",
        }
    }
    pub fn coder(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Tiff => "tiff",
            other => other.ext(),
        }
    }
    /// The name shown in format lists.
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Png => "PNG",
            Self::Jxl => "JPEG XL",
            Self::Avif => "AVIF",
            Self::Gif => "GIF",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Ico => "ICO",
            Self::Tga => "TGA",
            Self::Pnm => "PPM",
            Self::Jp2 => "JPEG 2000",
            Self::Pdf => "PDF",
        }
    }
    /// The format that the extension of `path` names.
    pub fn from_path(path: &Path) -> Option<Format> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "jpeg" | "jfif" => Some(Format::Jpeg),
            "tiff" => Some(Format::Tiff),
            "pnm" | "pbm" | "pgm" => Some(Format::Pnm),
            "j2k" => Some(Format::Jp2),
            other => Format::ALL.into_iter().find(|f| f.ext() == other),
        }
    }
    /// Whether the format has a lossy quality setting.
    pub fn has_quality(self) -> bool {
        matches!(self, Format::Jpeg | Format::Webp | Format::Jxl | Format::Avif | Format::Jp2 | Format::Pdf)
    }
}

/// TIFF compression schemes offered by the Save dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TiffCompression {
    None,
    #[default]
    Lzw,
    Zip,
    Jpeg,
    PackBits,
}

impl TiffCompression {
    pub const ALL: [TiffCompression; 5] = [
        TiffCompression::None,
        TiffCompression::Lzw,
        TiffCompression::Zip,
        TiffCompression::Jpeg,
        TiffCompression::PackBits,
    ];
    pub fn name(self) -> &'static str {
        match self {
            TiffCompression::None => "None",
            TiffCompression::Lzw => "LZW",
            TiffCompression::Zip => "ZIP (Deflate)",
            TiffCompression::Jpeg => "JPEG",
            TiffCompression::PackBits => "PackBits",
        }
    }
    fn magick(self) -> &'static str {
        match self {
            TiffCompression::None => "None",
            TiffCompression::Lzw => "LZW",
            TiffCompression::Zip => "Zip",
            TiffCompression::Jpeg => "JPEG",
            TiffCompression::PackBits => "RLE",
        }
    }
}

/// How an image is encoded: the quality and the options of each format.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Encoding {
    pub quality: u8,
    /// JPEG: progressive scan.
    pub progressive: bool,
    /// Save in grey levels.
    pub grayscale: bool,
    /// JPEG: no chroma subsampling (4:4:4).
    pub full_chroma: bool,
    /// JPEG: the largest file size in kilobytes; the quality is lowered to reach it.
    pub target_kb: Option<u32>,
    /// PNG: zlib compression level, 0–9.
    pub png_level: u8,
    pub tiff: TiffCompression,
    /// GIF and PNG: interlaced.
    pub interlace: bool,
    /// GIF and PNG: the colour saved as transparent.
    pub transparent: Option<[u8; 3]>,
}

impl Default for Encoding {
    fn default() -> Self {
        Self {
            quality: 80,
            progressive: false,
            grayscale: false,
            full_chroma: false,
            target_kb: None,
            png_level: 6,
            tiff: TiffCompression::Lzw,
            interlace: false,
            transparent: None,
        }
    }
}

impl Encoding {
    pub fn with_quality(quality: u8) -> Self {
        Self { quality, ..Self::default() }
    }
}

/// The ImageMagick arguments that encode in `format` with `encoding`, after the input image.
pub fn encoding_args(format: Format, encoding: &Encoding) -> Vec<String> {
    let mut args: Vec<String> = vec!["-strip".into()];
    let mut define = |value: String| {
        args.push("-define".into());
        args.push(value);
    };
    match format {
        Format::Jxl => define("jxl:effort=7".into()),
        Format::Webp if encoding.quality == 100 => {
            define("webp:lossless=true".into());
            define("webp:exact=true".into());
        }
        Format::Webp => define("webp:method=6".into()),
        Format::Png => define(format!("png:compression-level={}", encoding.png_level.min(9))),
        Format::Jpeg => {
            if let Some(kb) = encoding.target_kb.filter(|kb| *kb > 0) {
                define(format!("jpeg:extent={kb}KB"));
            }
        }
        _ => {}
    }
    if format.has_quality() {
        args.extend(["-quality".into(), encoding.quality.to_string()]);
    }
    if format == Format::Jpeg {
        if encoding.progressive {
            args.extend(["-interlace".into(), "JPEG".into()]);
        }
        if encoding.full_chroma {
            args.extend(["-sampling-factor".into(), "1x1".into()]);
        }
    }
    if matches!(format, Format::Gif | Format::Png) && encoding.interlace {
        args.extend(["-interlace".into(), if format == Format::Gif { "GIF" } else { "PNG" }.into()]);
    }
    if let Some([r, g, b]) = encoding.transparent.filter(|_| matches!(format, Format::Gif | Format::Png)) {
        args.extend(["-transparent".into(), format!("#{r:02x}{g:02x}{b:02x}")]);
    }
    if format == Format::Tiff {
        args.extend(["-compress".into(), encoding.tiff.magick().into()]);
    }
    if format == Format::Ico {
        // Icons are at most 256 pixels on each side.
        args.extend(["-resize".into(), "256x256>".into()]);
    }
    if encoding.grayscale {
        args.extend(["-colorspace".into(), "Gray".into()]);
    }
    args
}

pub(crate) const DEFAULT_JXL_QUALITY: u8 = 90;

pub(crate) fn encoding_options(command: &mut Command, format: &str, quality: u8) {
    command.args(["-strip", "-quality", &quality.to_string()]);
    if format.eq_ignore_ascii_case("jxl") {
        command.args(["-define", "jxl:effort=7"]);
    }
    if format.eq_ignore_ascii_case("webp") && quality == 100 {
        command.args(["-define", "webp:lossless=true", "-define", "webp:exact=true"]);
    }
}

pub fn export(pixels: &RgbaImage, dest: &Path, format: Format, quality: u8) -> Result<()> {
    export_impl(pixels, dest, format, &Encoding::with_quality(quality), true)
}
pub fn export_new(pixels: &RgbaImage, dest: &Path, format: Format, quality: u8) -> Result<()> {
    export_impl(pixels, dest, format, &Encoding::with_quality(quality), false)
}
/// Saves `pixels` to a new file `dest`, never replacing one, with every option of `encoding`.
pub fn export_new_with(pixels: &RgbaImage, dest: &Path, format: Format, encoding: &Encoding) -> Result<()> {
    export_impl(pixels, dest, format, encoding, false)
}
/// Saves `pixels` to `dest`, replacing it, with every option of `encoding`.
pub fn export_with(pixels: &RgbaImage, dest: &Path, format: Format, encoding: &Encoding) -> Result<()> {
    export_impl(pixels, dest, format, encoding, true)
}
fn export_impl(
    pixels: &RgbaImage,
    dest: &Path,
    format: Format,
    encoding: &Encoding,
    overwrite: bool,
) -> Result<()> {
    let input = tempfile::Builder::new()
        .suffix(".png")
        .tempfile()
        .map_err(|e| Error::Detailed { message: "Create temporary PNG", detail: e.to_string() })?;
    pixels
        .save_with_format(input.path(), image::ImageFormat::Png)
        .map_err(|e| Error::Detailed { message: "Write temporary PNG", detail: e.to_string() })?;
    let temp = crate::publish::stage_in(dest.parent().unwrap_or(Path::new(".")), ".tmp")
        .map_err(|e| Error::Detailed { message: "Create output file", detail: e.to_string() })?;
    let target = format!("{}:{}", format.coder(), temp.path().to_string_lossy());
    let mut c = command("magick");
    c.arg(input.path());
    if matches!(format, Format::Jpeg | Format::Pnm | Format::Jp2 | Format::Pdf | Format::Bmp) {
        c.args(["-background", "white", "-alpha", "remove", "-alpha", "off"]);
    }
    c.args(encoding_args(format, encoding));
    checked(c.arg(target))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| Error::Detailed { message: "Sync output", detail: e.to_string() })?;
    if overwrite {
        publish(temp, dest, Collision::Replace)
            .map_err(|e| Error::Detailed { message: "Replace destination", detail: e.to_string() })
    } else {
        publish(temp, dest, Collision::Refuse)
            .map_err(|e| Error::Detailed { message: "Save destination", detail: e.to_string() })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct JpegInfo {
    pub width: u32,
    pub height: u32,
    pub mcu: (u32, u32),
    pub orientation: u32,
}

pub fn jpeg_info(data: &[u8]) -> Result<JpegInfo> {
    if data.get(..2) != Some(&[0xff, 0xd8]) {
        return Err(Error::Message("Not a JPEG."));
    }
    let orientation = exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(data))
        .ok()
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0))
        })
        .unwrap_or(1);
    let mut pos = 2;
    while pos + 4 <= data.len() {
        if data[pos] != 0xff {
            return Err(Error::Message("Invalid JPEG header."));
        }
        while pos < data.len() && data[pos] == 0xff {
            pos += 1;
        }
        let marker = *data.get(pos).ok_or(Error::Message("Truncated JPEG"))?;
        pos += 1;
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let len = u16::from_be_bytes([
            *data.get(pos).ok_or(Error::Message("Truncated JPEG"))?,
            *data.get(pos + 1).ok_or(Error::Message("Truncated JPEG"))?,
        ]) as usize;
        if len < 2 || pos + len > data.len() {
            return Err(Error::Message("Invalid JPEG segment."));
        }
        if matches!(marker, 0xc0..=0xc2) {
            let s = &data[pos + 2..pos + len];
            if s.len() < 6 || s.len() < 6 + s[5] as usize * 3 {
                return Err(Error::Message("Invalid SOF"));
            }
            let h = u16::from_be_bytes([s[1], s[2]]) as u32;
            let w = u16::from_be_bytes([s[3], s[4]]) as u32;
            let mut mx = 1;
            let mut my = 1;
            for component in s[6..].as_chunks::<3>().0.iter().take(s[5] as usize) {
                mx = mx.max((component[1] >> 4) as u32);
                my = my.max((component[1] & 15) as u32);
            }
            if w == 0 || h == 0 || mx > 4 || my > 4 {
                return Err(Error::Message("Invalid JPEG dimensions"));
            }
            return Ok(JpegInfo { width: w, height: h, mcu: (mx * 8, my * 8), orientation });
        }
        pos += len;
    }
    Err(Error::Message("JPEG without a compatible header."))
}

// Undo retains the bytes on disk, independent of image re-encoding.
pub struct FileUndo {
    pub path: PathBuf,
    pub backup: tempfile::NamedTempFile,
    expected: u64,
}
fn fingerprint(data: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}
impl FileUndo {
    pub fn restore(self) -> Result<PathBuf> {
        let current = std::fs::read(&self.path)?;
        if fingerprint(&current) != self.expected {
            return Err(Error::Message("The file was changed by another program after the crop. The restore was canceled to preserve those changes."));
        }
        let temp = stage_in(self.path.parent().unwrap_or(Path::new(".")), ".tmp")?;
        std::fs::copy(self.backup.path(), temp.path())?;
        publish(temp, &self.path, Collision::Replace)?;
        Ok(self.path)
    }
}

pub fn lossless_crop(path: &Path, crop: Crop) -> Result<FileUndo> {
    let original = std::fs::read(path)?;
    let info = jpeg_info(&original)?;
    if info.orientation != 1 {
        return Err(Error::Message("This JPEG has an EXIF orientation. Lossless selections in this version require normal orientation (1). Use a regular selection for this image."));
    }
    let crop = crop.aligned(info.width, info.height, info.mcu);
    let mut backup = tempfile::NamedTempFile::new()?;
    backup.write_all(&original)?;
    let temp = stage_in(path.parent().unwrap_or(Path::new(".")), ".jpg")?;
    let geometry = format!("{}x{}+{}+{}", crop.w, crop.h, crop.x, crop.y);
    checked(
        command("jpegtran").args(["-copy", "all", "-crop", &geometry, "-outfile"]).arg(temp.path()).arg(path),
    )?;
    let result = std::fs::read(temp.path())?;
    let actual = jpeg_info(&result)?;
    if actual.width != crop.w || actual.height != crop.h {
        return Err(Error::Message(
            "The codec produced a crop that differs from the selection. The original was preserved.",
        ));
    }
    // Do not overwrite a file changed by another program during processing.
    if std::fs::read(path)? != original {
        return Err(Error::Message("The file was changed by another program. The crop was canceled."));
    }
    publish(temp, path, Collision::Replace)?;
    Ok(FileUndo { path: path.to_owned(), backup, expected: fingerprint(&result) })
}

/// Rotate JPEG coefficients and save a numbered copy, preserving the source.
pub fn save_lossless_rotation(path: &Path, degrees: u16) -> Result<PathBuf> {
    if !matches!(degrees, 90 | 180 | 270) {
        return Err(Error::Message("Invalid rotation."));
    }
    let original = std::fs::read(path)?;
    let info = jpeg_info(&original)?;
    if info.orientation != 1 {
        return Err(Error::Message(
            "This JPEG has an EXIF orientation. Use regular rotation for this image.",
        ));
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    let temp = stage_in(parent, "")?;
    checked(
        command("jpegtran")
            .args(["-copy", "all", "-perfect", "-rotate", &degrees.to_string(), "-outfile"])
            .arg(temp.path())
            .arg(path),
    )
    .map_err(|e| Error::Detailed {
        message:
            "Could not rotate this JPEG losslessly without trimming its edges. The original was preserved.",
        detail: e.to_string(),
    })?;
    let result = jpeg_info(&std::fs::read(temp.path())?)?;
    let expected = if degrees == 180 { (info.width, info.height) } else { (info.height, info.width) };
    if (result.width, result.height) != expected {
        return Err(Error::Message("Unexpected dimensions. The original was preserved."));
    }
    if std::fs::read(path)? != original {
        return Err(Error::Message("The file was changed by another program. Rotation canceled."));
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or(std::ffi::OsStr::new("jpg")).to_string_lossy();
    publish_numbered(temp, parent, &stem, "rotate", &ext)
}

/// Save a lossless selection beside its source without changing or overwriting it.
pub fn save_lossless_crop(path: &Path, crop: Crop) -> Result<PathBuf> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let working =
        tempfile::Builder::new().prefix(".lumeview-selection-").suffix(".jpg").tempfile_in(parent)?;
    let working = working.into_temp_path();
    std::fs::copy(path, &working)?;
    let undo = lossless_crop(&working, crop)?;
    drop(undo);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or(std::ffi::OsStr::new("jpg")).to_string_lossy();
    let mut output = stage_in(parent, "")?;
    output.write_all(&std::fs::read(&working)?)?;
    publish_numbered(output, parent, &stem, "crop", &extension)
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    /// Needs ImageMagick: `cargo test --bin lumeview transparent_color_is_saved -- --ignored`.
    #[test]
    #[ignore]
    fn transparent_color_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let pixels = RgbaImage::from_fn(4, 1, |x, _| {
            if x < 2 {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([10, 20, 30, 255])
            }
        });
        let encoding = Encoding { transparent: Some([255, 255, 255]), ..Encoding::default() };
        for format in [Format::Png, Format::Gif] {
            let path = dir.path().join(format!("t.{}", format.ext()));
            export_with(&pixels, &path, format, &encoding).unwrap();
            let saved = image::open(&path).unwrap().to_rgba8();
            assert_eq!((saved.get_pixel(0, 0)[3], saved.get_pixel(3, 0)[3]), (0, 255), "{format:?}");
        }
    }
    #[test]
    fn encoding_arguments_follow_the_format_options() {
        let args = |format, encoding: Encoding| encoding_args(format, &encoding).join(" ");
        let jpeg = Encoding {
            quality: 85,
            progressive: true,
            full_chroma: true,
            target_kb: Some(300),
            ..Encoding::default()
        };
        assert_eq!(
            args(Format::Jpeg, jpeg),
            "-strip -define jpeg:extent=300KB -quality 85 -interlace JPEG -sampling-factor 1x1"
        );
        assert_eq!(
            args(Format::Png, Encoding { png_level: 9, ..Encoding::default() }),
            "-strip -define png:compression-level=9"
        );
        assert_eq!(
            args(Format::Tiff, Encoding { tiff: TiffCompression::Zip, ..Encoding::default() }),
            "-strip -compress Zip"
        );
        assert_eq!(
            args(Format::Gif, Encoding { interlace: true, grayscale: true, ..Encoding::default() }),
            "-strip -interlace GIF -colorspace Gray"
        );
        let white = Encoding { transparent: Some([255, 255, 255]), ..Encoding::default() };
        assert!(args(Format::Png, white).ends_with("-transparent #ffffff"));
        assert!(!args(Format::Jpeg, white).contains("-transparent"));
        assert!(args(Format::Webp, Encoding::with_quality(100)).contains("webp:lossless=true"));
        assert!(args(Format::Ico, Encoding::default()).contains("256x256>"));
        for format in Format::ALL {
            assert_eq!(Format::from_path(Path::new(&format!("a.{}", format.ext()))), Some(format));
        }
        assert_eq!(Format::from_path(Path::new("b.JPEG")), Some(Format::Jpeg));
        assert_eq!(Format::from_path(Path::new("c.xyz")), None);
    }

    use super::*;
    #[test]
    fn lossless_webp_and_jpeg_xl_preserve_exported_rgba() {
        let dir = tempfile::tempdir().unwrap();
        let pixels = RgbaImage::from_fn(24, 16, |x, y| {
            image::Rgba([(x * 9) as u8, (y * 13) as u8, (x ^ y) as u8, (x * 11) as u8])
        });
        for format in [Format::Webp, Format::Jxl] {
            let path = dir.path().join(format!("lossless.{}", format.ext()));
            export_new(&pixels, &path, format, 100).unwrap();
            assert_eq!(&*load(&path).unwrap().pixels, &pixels, "{format:?}");
        }
    }
    #[test]
    fn jpeg_xl_export_open_and_original_save_preserve_dimensions_and_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.jxl");
        let pixels = RgbaImage::from_pixel(24, 16, image::Rgba([40, 60, 80, 128]));
        export_new(&pixels, &path, Format::Jxl, 50).unwrap();
        assert_eq!(crate::model::folder_files(&path, Default::default()), vec![path.clone()]);
        let decoded = load(&path).unwrap().pixels;
        assert_eq!(decoded.dimensions(), (24, 16));
        assert_eq!(decoded.get_pixel(10, 10)[3], 128);

        let edited = RgbaImage::from_pixel(12, 8, image::Rgba([80, 60, 40, 192]));
        crate::image_details::save_original(&edited, &path, 50).unwrap();
        let decoded = load(&path).unwrap().pixels;
        assert_eq!(decoded.dimensions(), (12, 8));
        assert_eq!(decoded.get_pixel(5, 5)[3], 192);
    }
    #[test]
    fn svg_and_svgz_render_through_imagemagick() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vector.svg");
        let svg=b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='16'><rect width='24' height='16' fill='#ff0000'/></svg>";
        std::fs::write(&path, svg).unwrap();
        assert!(crate::model::supported(&path));
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.pixels.dimensions(), (24, 16));
        assert_eq!(*loaded.pixels.get_pixel(10, 10), image::Rgba([255, 0, 0, 255]));
        let compressed = dir.path().join("vector.svgz");
        let mut gzip = flate2::write::GzEncoder::new(
            std::fs::File::create(&compressed).unwrap(),
            flate2::Compression::default(),
        );
        gzip.write_all(svg).unwrap();
        gzip.finish().unwrap();
        assert_eq!(load(&compressed).unwrap().pixels.dimensions(), (24, 16));
    }
    #[test]
    fn lossless_rotation_preserves_source_and_rejects_imperfect_edges() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.jpg");
        export(&RgbaImage::from_pixel(64, 32, image::Rgba([80, 120, 160, 255])), &path, Format::Jpeg, 80)
            .unwrap();
        let original = std::fs::read(&path).unwrap();
        for (degrees, name, dims) in [
            (90, "page_rotate.jpg", (32, 64)),
            (270, "page_rotate1.jpg", (32, 64)),
            (180, "page_rotate2.jpg", (64, 32)),
        ] {
            let saved = save_lossless_rotation(&path, degrees).unwrap();
            assert_eq!(saved.file_name().unwrap(), name);
            let info = jpeg_info(&std::fs::read(saved).unwrap()).unwrap();
            assert_eq!((info.width, info.height), dims);
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }
        export(&RgbaImage::from_pixel(31, 31, image::Rgba([80, 120, 160, 255])), &path, Format::Jpeg, 80)
            .unwrap();
        let original = std::fs::read(&path).unwrap();
        assert!(save_lossless_rotation(&path, 90).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
    #[test]
    fn lossless_copies_are_numbered_and_preserve_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.jpg");
        export(&RgbaImage::from_pixel(64, 64, image::Rgba([80, 120, 160, 255])), &path, Format::Jpeg, 80)
            .unwrap();
        let original = std::fs::read(&path).unwrap();
        let crop = Crop { x: 0, y: 0, w: 32, h: 32 };
        for name in ["page_crop.jpg", "page_crop1.jpg", "page_crop2.jpg"] {
            let saved = save_lossless_crop(&path, crop).unwrap();
            assert_eq!(saved.file_name().unwrap(), name);
            let info = jpeg_info(&std::fs::read(saved).unwrap()).unwrap();
            assert_eq!((info.width, info.height), (32, 32));
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }
    }
    #[test]
    fn native_decoder_preserves_exif_orientation_and_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("portrait.jpg");
        export(&RgbaImage::from_pixel(32, 16, image::Rgba([20, 40, 80, 255])), &path, Format::Jpeg, 80)
            .unwrap();
        let jpg = std::fs::read(&path).unwrap();
        let exif = [
            b'E', b'x', b'i', b'f', 0, 0, b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 6,
            0, 0, 0, 0, 0, 0, 0,
        ];
        let mut oriented = vec![255, 216, 255, 225];
        oriented.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        oriented.extend_from_slice(&exif);
        oriented.extend_from_slice(&jpg[2..]);
        std::fs::write(&path, &oriented).unwrap();
        assert_eq!(load(&path).unwrap().pixels.dimensions(), (16, 32));
        assert_eq!(jpeg_info(&oriented).unwrap().orientation, 6);
        let png = dir.path().join("alpha.not-png");
        let rgba = RgbaImage::from_pixel(4, 3, image::Rgba([15, 30, 40, 100]));
        rgba.save_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!(load(&png).unwrap().pixels.as_ref(), &rgba);
    }

    #[test]
    #[ignore = "Manual release benchmark, needs LUMEVIEW_BENCH_DIR"]
    fn benchmark_navigation_decode() {
        let dir = PathBuf::from(std::env::var_os("LUMEVIEW_BENCH_DIR").expect("Set LUMEVIEW_BENCH_DIR"));
        for name in ["large.jpg", "large.webp"] {
            let path = dir.join(name);
            let mut old = 0.0;
            let mut native = 0.0;
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let png = checked(command("magick").arg(&path).args([
                    "-auto-orient",
                    "-colorspace",
                    "sRGB",
                    "-depth",
                    "8",
                    "png:-",
                ]))
                .unwrap();
                let previous =
                    image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap().to_rgba8();
                old += start.elapsed().as_secs_f64();
                let start = std::time::Instant::now();
                let current = load(&path).unwrap();
                native += start.elapsed().as_secs_f64();
                assert_eq!(current.pixels.dimensions(), previous.dimensions());
                std::hint::black_box(current);
            }
            println!(
                "BENCH {name}: previous {:.1} ms, native {:.1} ms, {:.1}x faster (3 iterations)",
                old / 3.0 * 1000.0,
                native / 3.0 * 1000.0,
                old / native
            );
        }
    }
    #[test]
    #[ignore = "Manual JPEG benchmark, needs LUMEVIEW_BENCH_JPEG"]
    fn benchmark_jpeg_open() {
        let path = PathBuf::from(std::env::var_os("LUMEVIEW_BENCH_JPEG").expect("Set LUMEVIEW_BENCH_JPEG"));
        for index in 0..10 {
            let start = std::time::Instant::now();
            let loaded = load(&path).unwrap();
            println!(
                "JPEG_OPEN {} {:.2} ms {}x{}",
                index,
                start.elapsed().as_secs_f64() * 1000.0,
                loaded.pixels.width(),
                loaded.pixels.height()
            );
            std::hint::black_box(loaded);
        }
    }
    #[test]
    fn jpeg_sampling_and_truncation() {
        let b = [255, 216, 255, 192, 0, 17, 8, 0, 100, 0, 200, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1];
        let j = jpeg_info(&b).unwrap();
        assert_eq!((j.width, j.height, j.mcu), (200, 100, (16, 16)));
        assert!(jpeg_info(&b[..15]).is_err());
        assert!(jpeg_info(b"not jpeg").is_err());
    }
    #[test]
    fn codecs_lossless_crop_undo_and_no_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fotografia com espaço.jpg");
        let pixels = RgbaImage::from_fn(128, 96, |x, y| {
            let v = ((x * 2 + y) % 255) as u8;
            image::Rgba([v, v, v, 255])
        });
        export_new(&pixels, &path, Format::Jpeg, 80).unwrap();
        let original = std::fs::read(&path).unwrap();
        assert!(export_new(&pixels, &path, Format::Jpeg, 80).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let before = load(&path).unwrap().pixels;
        let c = Crop { x: 16, y: 16, w: 80, h: 64 };
        let undo = lossless_crop(&path, c).unwrap();
        let after = load(&path).unwrap().pixels;
        assert_eq!(&*after, &image::imageops::crop_imm(&*before, c.x, c.y, c.w, c.h).to_image());
        undo.restore().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let webp = dir.path().join("image.webp");
        export_new(&pixels, &webp, Format::Webp, 80).unwrap();
        assert_eq!(load(&webp).unwrap().pixels.dimensions(), (128, 96));
        let avif = dir.path().join("image.avif");
        checked(command("magick").arg(&path).arg(&avif)).unwrap();
        assert_eq!(load(&avif).unwrap().pixels.dimensions(), (128, 96));
        let renamed = dir.path().join("formato-renomeado.bin");
        std::fs::rename(&avif, &renamed).unwrap();
        assert_eq!(load(&renamed).unwrap().pixels.dimensions(), (128, 96));
        let mut alpha = pixels.clone();
        for p in alpha.pixels_mut() {
            p.0 = [255, 0, 0, 0];
        }
        let white = dir.path().join("white.jpg");
        export(&alpha, &white, Format::Jpeg, 80).unwrap();
        assert!(load(&white).unwrap().pixels.pixels().all(|p| p[0] > 250 && p[1] > 250 && p[2] > 250));
    }
    #[test]
    fn undo_refuses_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("original.jpg");
        export(&RgbaImage::from_pixel(64, 64, image::Rgba([20, 40, 80, 255])), &p, Format::Jpeg, 80).unwrap();
        let undo = lossless_crop(&p, Crop { x: 0, y: 0, w: 32, h: 32 }).unwrap();
        std::fs::write(&p, b"external change").unwrap();
        assert!(undo.restore().is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"external change");
    }
}
