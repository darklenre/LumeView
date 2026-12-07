//! Printing through the XDG desktop portal (org.freedesktop.portal.Print): the portal shows the
//! desktop's print dialog, then receives a PDF with one page per image, each fitted to the
//! chosen paper.
use super::PrintPages;
use crate::error::{Error, Result};
use image::RgbaImage;
use std::io::Write;

const POINTS_PER_MM: f64 = 72.0 / 25.4;

/// Paper and margins in millimetres, in the orientation the page is printed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Page {
    pub width: f64,
    pub height: f64,
    pub margins: [f64; 4], // top, right, bottom, left
}

impl Default for Page {
    fn default() -> Self {
        // A4 with the portal backends' usual 6.35 mm margins.
        Self { width: 210.0, height: 297.0, margins: [6.35; 4] }
    }
}

/// Paper chosen in the print dialog and the portal's token for the matching print request.
pub(super) struct Prepared {
    page: Page,
    token: u32,
}

fn unavailable(_: ashpd::Error) -> Error {
    Error::Message("Printing requires xdg-desktop-portal.")
}

fn cancelled(error: &ashpd::Error) -> bool {
    matches!(error, ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled))
}

/// Shows the desktop's print dialog attached to the main window; Ok(None) when cancelled.
/// Like the file dialogs, this runs on the UI thread while the dialog is open.
pub(super) fn prepare(title: &str) -> Result<Option<Prepared>> {
    use ashpd::desktop::print::{Orientation, PageSetup, PrintProxy, Settings};
    pollster::block_on(async {
        let proxy = PrintProxy::new().await.map_err(unavailable)?;
        // Kept alive until the dialog closes: on Wayland it holds the xdg-foreign export.
        let parent = match super::parent_window::get() {
            Some(p) => ashpd::WindowIdentifier::from_raw_handle(&p.window, Some(&p.display)).await,
            None => None,
        };
        let request = proxy
            .prepare_print(parent.as_ref(), title, Settings::default(), PageSetup::default(), None, true)
            .await
            .map_err(unavailable)?;
        let prepared = match request.response() {
            Ok(prepared) => prepared,
            Err(e) if cancelled(&e) => return Ok(None),
            Err(e) => return Err(Error::Portal(e.to_string())),
        };
        let setup = &prepared.page_setup;
        let mut page = Page::default();
        if let (Some(width), Some(height)) = (setup.width, setup.height) {
            if width > 0.0 && height > 0.0 {
                page.width = width;
                page.height = height;
            }
        }
        for (margin, value) in page.margins.iter_mut().zip([
            setup.margin_top,
            setup.margin_right,
            setup.margin_bottom,
            setup.margin_left,
        ]) {
            if let Some(value) = value.filter(|v| *v >= 0.0) {
                *margin = value;
            }
        }
        // The portal reports portrait paper dimensions plus an orientation.
        if matches!(setup.orientation, Some(Orientation::Landscape | Orientation::ReverseLandscape)) {
            std::mem::swap(&mut page.width, &mut page.height);
            page.margins.rotate_right(1);
        }
        Ok(Some(Prepared { page, token: prepared.token }))
    })
}

/// Sends the pages as a PDF with the settings chosen in `prepare`. Runs on a worker thread;
/// Ok(false) if the portal reports the job as cancelled.
pub(super) fn submit(pages: PrintPages, title: &str, prepared: Prepared) -> Result<bool> {
    pollster::block_on(async {
        let proxy = ashpd::desktop::print::PrintProxy::new().await.map_err(unavailable)?;
        let file = tempfile::Builder::new().prefix("lumeview-print-").suffix(".pdf").tempfile()?;
        let mut writer = std::io::BufWriter::new(file.as_file());
        pdf(pages.count, pages.render, prepared.page, &mut writer)?;
        writer.flush()?;
        drop(writer);
        file.as_file().sync_all()?;
        let reopened = std::fs::File::open(file.path())?;
        let request = proxy
            .print(None, title, &reopened, Some(prepared.token), true)
            .await
            .map_err(|e| Error::Portal(e.to_string()))?;
        match request.response() {
            Ok(()) => Ok(true),
            Err(e) if cancelled(&e) => Ok(false),
            Err(e) => Err(Error::Portal(e.to_string())),
        }
    })
}

/// The image flattened on white and JPEG-compressed, with its size.
fn page_jpeg(pixels: &RgbaImage) -> Result<(Vec<u8>, u32, u32)> {
    let (width, height) = pixels.dimensions();
    if width == 0 || height == 0 {
        return Err(Error::Message("Empty image."));
    }
    let mut rgb = image::RgbImage::new(width, height);
    for (out, p) in rgb.pixels_mut().zip(pixels.pixels()) {
        let alpha = u16::from(p[3]);
        *out = image::Rgb(std::array::from_fn(|i| {
            ((u16::from(p[i]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        }));
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode_image(&rgb)?;
    Ok((jpeg, width, height))
}

/// A writer that remembers how many bytes it wrote and where each PDF object starts.
struct PdfWriter<'a, W: Write> {
    out: &'a mut W,
    written: usize,
    offsets: Vec<usize>,
}

impl<W: Write> PdfWriter<'_, W> {
    fn bytes(&mut self, bytes: &[u8]) -> Result<()> {
        self.out.write_all(bytes)?;
        self.written += bytes.len();
        Ok(())
    }
    /// Writes the next object, numbered from 1 in the order written.
    fn object(&mut self, head: &str, stream: Option<&[u8]>) -> Result<()> {
        self.offsets.push(self.written);
        self.bytes(format!("{} 0 obj\n{head}\n", self.offsets.len()).as_bytes())?;
        if let Some(stream) = stream {
            self.bytes(b"stream\n")?;
            self.bytes(stream)?;
            self.bytes(b"\nendstream\n")?;
        }
        self.bytes(b"endobj\n")
    }
}

/// Writes a PDF of `count` pages to `out`: page `n` holds the image `render(n)` (alpha flattened
/// on white, JPEG-compressed) fitted and centred inside the margins. Each image is rendered,
/// encoded and written before the next one.
pub(super) fn pdf(
    count: usize,
    mut render: impl FnMut(usize) -> Result<RgbaImage>,
    page: Page,
    out: &mut impl Write,
) -> Result<()> {
    if count == 0 {
        return Err(Error::Message("Empty image."));
    }
    let [top, right, bottom, left] = page.margins.map(|m| m * POINTS_PER_MM);
    let (page_w, page_h) = (page.width * POINTS_PER_MM, page.height * POINTS_PER_MM);
    let (area_w, area_h) = ((page_w - left - right).max(1.0), (page_h - top - bottom).max(1.0));
    let mut pdf = PdfWriter { out, written: 0, offsets: Vec::new() };
    pdf.bytes(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
    // Objects 1 and 2 are the catalog and the page tree; page n uses objects 3n + 3 to 3n + 5.
    let kids: Vec<String> = (0..count).map(|n| format!("{} 0 R", 3 * n + 3)).collect();
    pdf.object("<< /Type /Catalog /Pages 2 0 R >>", None)?;
    pdf.object(&format!("<< /Type /Pages /Kids [{}] /Count {count} >>", kids.join(" ")), None)?;
    for n in 0..count {
        let (jpeg, width, height) = page_jpeg(&render(n)?)?;
        let scale = (area_w / f64::from(width)).min(area_h / f64::from(height));
        let (draw_w, draw_h) = (f64::from(width) * scale, f64::from(height) * scale);
        let (x, y) = (left + (area_w - draw_w) / 2.0, bottom + (area_h - draw_h) / 2.0);
        let contents = format!("q {draw_w:.3} 0 0 {draw_h:.3} {x:.3} {y:.3} cm /Im0 Do Q\n");
        pdf.object(
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.3} {page_h:.3}] \
                 /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>",
                3 * n + 4,
                3 * n + 5
            ),
            None,
        )?;
        pdf.object(
            &format!(
                "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB \
                 /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
                jpeg.len()
            ),
            Some(&jpeg),
        )?;
        pdf.object(&format!("<< /Length {} >>", contents.len()), Some(contents.as_bytes()))?;
    }
    let xref = pdf.written;
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", pdf.offsets.len() + 1);
    for offset in &pdf.offsets {
        tail.push_str(&format!("{offset:010} 00000 n \n"));
    }
    tail.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        pdf.offsets.len() + 1
    ));
    pdf.bytes(tail.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_has_valid_xref_and_fits_the_image_inside_the_margins() {
        let pixels = RgbaImage::from_pixel(400, 200, image::Rgba([10, 20, 30, 128]));
        let pdf = write(1, &pixels);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        // Byte offsets: the JPEG stream is binary, so search bytes rather than lossy text.
        let xref = pdf.windows(6).rposition(|w| w == b"\nxref\n").unwrap() + 1;
        let tail = std::str::from_utf8(&pdf[xref..]).unwrap();
        // Every xref entry points at the start of its object.
        for (number, line) in tail.lines().skip(3).take(5).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(pdf[offset..].starts_with(format!("{} 0 obj", number + 1).as_bytes()));
        }
        let startxref: usize =
            tail[tail.find("startxref\n").unwrap() + 10..].lines().next().unwrap().parse().unwrap();
        assert_eq!(startxref, xref);
        let text = String::from_utf8_lossy(&pdf);
        // A 2:1 image on A4 portrait is limited by the width: 210 - 2 * 6.35 mm.
        let expected = (210.0 - 12.7) * POINTS_PER_MM;
        assert!(text.contains(&format!("q {expected:.3} 0 0 {:.3}", expected / 2.0)));
    }
    fn write(count: usize, pixels: &RgbaImage) -> Vec<u8> {
        let mut out = Vec::new();
        pdf(count, |_| Ok(pixels.clone()), Page::default(), &mut out).unwrap();
        out
    }
    #[test]
    fn every_page_gets_its_objects() {
        let pdf = write(3, &RgbaImage::from_pixel(20, 30, image::Rgba([1, 2, 3, 255])));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Kids [3 0 R 6 0 R 9 0 R] /Count 3"));
        assert!(text.contains("9 0 obj\n<< /Type /Page") && text.contains("/Im0 10 0 R"));
        let xref = pdf.windows(6).rposition(|w| w == b"\nxref\n").unwrap() + 1;
        let tail = std::str::from_utf8(&pdf[xref..]).unwrap();
        for (number, line) in tail.lines().skip(3).take(11).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(pdf[offset..].starts_with(format!("{} 0 obj", number + 1).as_bytes()));
        }
    }
    #[test]
    fn empty_image_is_rejected() {
        let mut out = Vec::new();
        assert!(pdf(1, |_| Ok(RgbaImage::new(0, 0)), Page::default(), &mut out).is_err());
        assert!(pdf(0, |_| Ok(RgbaImage::new(1, 1)), Page::default(), &mut out).is_err());
    }
}
