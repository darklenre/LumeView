//! Multipage documents (TIFF, PDF, DCX): counting pages, extracting them, combining images into
//! one document and appending a page. Everything goes through ImageMagick.

use crate::{
    backend::{self, checked, command, Format},
    error::{Error, Result},
    publish::{self, Collision},
};
use image::RgbaImage;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Extensions of formats that can hold several pages.
const MULTIPAGE: &[&str] = &["tif", "tiff", "pdf", "dcx"];

/// Whether `path` names a format that can hold several pages.
pub fn multipage(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MULTIPAGE.contains(&e.to_ascii_lowercase().as_str()))
}

/// The number of pages of `path`.
pub fn count(path: &Path) -> Result<usize> {
    let output = checked(command("magick").args(["identify", "-ping", "-format", "%n\\n"]).arg(path))?;
    String::from_utf8_lossy(&output)
        .lines()
        .next()
        .and_then(|line| line.trim().parse().ok())
        .ok_or(Error::Message("Could not count the pages."))
}

/// Writes every page of `path` as a PNG file in `folder`, named after `stem` and numbered;
/// existing files are never replaced. Returns how many pages were written.
pub fn extract(path: &Path, folder: &Path, stem: &str) -> Result<usize> {
    let pages = count(path)?;
    let digits = pages.to_string().len().max(3);
    for page in 0..pages {
        let loaded = backend::load_magick_page(path, None, page)?;
        let dest = folder.join(format!("{stem}_page{:0digits$}.png", page + 1));
        let staged = publish::stage_in(folder, ".png")?;
        loaded
            .pixels
            .write_to(&mut std::io::BufWriter::new(staged.as_file()), image::ImageFormat::Png)
            .map_err(|e| Error::Detailed { message: "Extract all pages", detail: e.to_string() })?;
        publish::publish(staged, &dest, Collision::Refuse)?;
    }
    Ok(pages)
}

/// The ImageMagick arguments that write a multipage `format` document.
fn document_args(format: Format, quality: u8) -> Vec<String> {
    match format {
        Format::Pdf => vec!["-quality".into(), quality.to_string(), "-compress".into(), "JPEG".into()],
        _ => vec!["-compress".into(), "LZW".into()],
    }
}

/// Combines `files`, one page each and in order, into a TIFF or PDF document at `dest`.
pub fn combine(files: &[PathBuf], dest: &Path, format: Format, quality: u8) -> Result<()> {
    if files.is_empty() {
        return Err(Error::Message("Add at least one image."));
    }
    let staged = publish::stage_in(dest.parent().unwrap_or(Path::new(".")), &format!(".{}", format.ext()))?;
    let target = format!("{}:{}", format.coder(), staged.path().to_string_lossy());
    let mut c = command("magick");
    c.args(files).arg("-auto-orient").arg("-adjoin").args(document_args(format, quality)).arg(target);
    checked(&mut c)?;
    publish::publish(staged, dest, Collision::Replace)
}

/// Adds `image` as the last page of the TIFF or PDF document at `document`.
pub fn append(document: &Path, image: &RgbaImage) -> Result<()> {
    let format = Format::from_path(document)
        .filter(|f| matches!(f, Format::Tiff | Format::Pdf))
        .ok_or(Error::Message("Choose a TIFF or PDF document."))?;
    let page = tempfile::Builder::new().suffix(".png").tempfile()?;
    image
        .save_with_format(page.path(), image::ImageFormat::Png)
        .map_err(|e| Error::Detailed { message: "Write temporary PNG", detail: e.to_string() })?;
    let staged =
        publish::stage_in(document.parent().unwrap_or(Path::new(".")), &format!(".{}", format.ext()))?;
    let target = format!("{}:{}", format.coder(), staged.path().to_string_lossy());
    let mut c = command("magick");
    c.arg(document).arg(page.path()).arg("-adjoin").args(document_args(format, 90)).arg(target);
    checked(&mut c)?;
    publish::publish(staged, document, Collision::Replace)
}

/// Where a page of a rebuilt document comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum PageSource {
    /// Page `n` (from 0) of the document being rebuilt.
    Page(usize),
    /// The first page of an image file.
    File(PathBuf),
}

/// A page of a rebuilt document: its source, turned clockwise by `turns` quarter turns.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPage {
    pub source: PageSource,
    pub turns: u8,
}

/// The ImageMagick arguments that read `pages` in order, each turned as asked, from `document`
/// and image files.
fn rebuild_inputs(document: &Path, pages: &[NewPage]) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    for page in pages {
        let input = match &page.source {
            PageSource::Page(n) => format!("{}[{n}]", document.to_string_lossy()),
            PageSource::File(path) => format!("{}[0]", path.to_string_lossy()),
        };
        let vector = match &page.source {
            PageSource::Page(_) => backend::is_vector(document),
            PageSource::File(path) => backend::is_vector(path),
        };
        args.push("(".into());
        if vector {
            args.extend(["-density", backend::VECTOR_DPI, "-background", "white"].map(OsString::from));
        }
        args.push(input.into());
        args.push("-auto-orient".into());
        if page.turns % 4 != 0 {
            args.extend(["-rotate".into(), (u32::from(page.turns % 4) * 90).to_string().into()]);
        }
        args.push(")".into());
    }
    args
}

/// Writes `pages` of `document` (reordered, turned, removed or taken from other files) as a TIFF
/// or PDF at `dest`, which may be `document` itself: the new file replaces it only once it is
/// complete.
pub fn rebuild(document: &Path, pages: &[NewPage], dest: &Path, quality: u8) -> Result<()> {
    if pages.is_empty() {
        return Err(Error::Message("A document needs at least one page."));
    }
    let format = Format::from_path(dest)
        .filter(|f| matches!(f, Format::Tiff | Format::Pdf))
        .ok_or(Error::Message("Choose a TIFF or PDF document."))?;
    let staged = publish::stage_in(dest.parent().unwrap_or(Path::new(".")), &format!(".{}", format.ext()))?;
    let target = format!("{}:{}", format.coder(), staged.path().to_string_lossy());
    let mut c = command("magick");
    c.args(rebuild_inputs(document, pages)).arg("-adjoin").args(document_args(format, quality)).arg(target);
    checked(&mut c)?;
    publish::publish(staged, dest, Collision::Replace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipage_formats_by_extension() {
        assert!(multipage(Path::new("a.TIF")));
        assert!(multipage(Path::new("b.pdf")));
        assert!(!multipage(Path::new("c.png")));
        assert_eq!(document_args(Format::Tiff, 90), ["-compress", "LZW"]);
        assert_eq!(document_args(Format::Pdf, 80), ["-quality", "80", "-compress", "JPEG"]);
    }

    #[test]
    fn rebuild_reads_pages_in_order_with_their_turns() {
        let pages = [
            NewPage { source: PageSource::Page(2), turns: 0 },
            NewPage { source: PageSource::File(PathBuf::from("extra.png")), turns: 1 },
            NewPage { source: PageSource::Page(0), turns: 6 },
        ];
        let args: Vec<String> = rebuild_inputs(Path::new("doc.tif"), &pages)
            .into_iter()
            .map(|a| a.into_string().unwrap())
            .collect();
        assert_eq!(
            args,
            [
                "(",
                "doc.tif[2]",
                "-auto-orient",
                ")",
                "(",
                "extra.png[0]",
                "-auto-orient",
                "-rotate",
                "90",
                ")",
                "(",
                "doc.tif[0]",
                "-auto-orient",
                "-rotate",
                "180",
                ")"
            ]
        );
        let pdf = rebuild_inputs(Path::new("doc.pdf"), &pages[..1]);
        assert_eq!(pdf[1..5], ["-density", "150", "-background", "white"].map(OsString::from));
    }

    /// Needs ImageMagick: `cargo test --bin lumeview pages_round_trip -- --ignored`.
    #[test]
    #[ignore]
    fn pages_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<PathBuf> = (0..3)
            .map(|n| {
                let path = dir.path().join(format!("{n}.png"));
                RgbaImage::from_pixel(8, 6, image::Rgba([n * 100, 0, 0, 255])).save(&path).unwrap();
                path
            })
            .collect();
        let tiff = dir.path().join("all.tif");
        combine(&files, &tiff, Format::Tiff, 90).unwrap();
        assert_eq!(count(&tiff).unwrap(), 3);
        append(&tiff, &RgbaImage::from_pixel(8, 6, image::Rgba([0, 200, 0, 255]))).unwrap();
        assert_eq!(count(&tiff).unwrap(), 4);
        let page = backend::load_magick_page(&tiff, None, 3).unwrap();
        assert_eq!(page.pixels.get_pixel(0, 0).0, [0, 200, 0, 255]);
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        assert_eq!(extract(&tiff, &out, "all").unwrap(), 4);
        assert!(out.join("all_page004.png").is_file());
        // Last page first and turned, the second page dropped, a file inserted, in place.
        let pages = [
            NewPage { source: PageSource::Page(3), turns: 1 },
            NewPage { source: PageSource::File(files[2].clone()), turns: 0 },
            NewPage { source: PageSource::Page(0), turns: 0 },
        ];
        rebuild(&tiff, &pages, &tiff, 90).unwrap();
        assert_eq!(count(&tiff).unwrap(), 3);
        let first = backend::load_magick_page(&tiff, None, 0).unwrap().pixels;
        assert_eq!((first.dimensions(), first.get_pixel(0, 0).0), ((6, 8), [0, 200, 0, 255]));
        let second = backend::load_magick_page(&tiff, None, 1).unwrap().pixels;
        assert_eq!(second.get_pixel(0, 0).0, [200, 0, 0, 255]);
    }
}
