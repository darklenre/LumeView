//! Printing on Linux through the XDG desktop portal (org.freedesktop.portal.Print): the portal
//! shows the desktop's print dialog, then receives a one-page PDF with the image fitted to the
//! chosen paper. Windows prints through the shell instead (backend::open_print_dialog).
use image::RgbaImage;
use std::io::Write;

const POINTS_PER_MM: f64 = 72.0 / 25.4;

/// Paper and margins in millimetres, in the orientation the page is printed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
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
pub struct Prepared {
    page: Page,
    token: u32,
}

fn unavailable(_: ashpd::Error) -> String {
    "A impressão requer o xdg-desktop-portal.".to_owned()
}

fn cancelled(error: &ashpd::Error) -> bool {
    matches!(error, ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled))
}

/// Shows the desktop's print dialog attached to the main window; Ok(None) when cancelled.
/// Like the file dialogs, this runs on the UI thread while the dialog is open.
pub fn prepare(title: &str) -> Result<Option<Prepared>, String> {
    use ashpd::desktop::print::{Orientation, PageSetup, PrintProxy, Settings};
    pollster::block_on(async {
        let proxy = PrintProxy::new().await.map_err(unavailable)?;
        // Kept alive until the dialog closes: on Wayland it holds the xdg-foreign export.
        let parent = match crate::platform::parent_window::get() {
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
            Err(e) => return Err(e.to_string()),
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

/// Sends the image as a PDF with the settings chosen in `prepare`. Runs on a worker thread;
/// Ok(false) if the portal reports the job as cancelled.
pub fn print(pixels: &RgbaImage, title: &str, prepared: Prepared) -> Result<bool, String> {
    pollster::block_on(async {
        let proxy = ashpd::desktop::print::PrintProxy::new().await.map_err(unavailable)?;
        let mut file = tempfile::Builder::new()
            .prefix("lumeview-print-")
            .suffix(".pdf")
            .tempfile()
            .map_err(|e| e.to_string())?;
        file.write_all(&pdf(pixels, prepared.page)?).map_err(|e| e.to_string())?;
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        let reopened = std::fs::File::open(file.path()).map_err(|e| e.to_string())?;
        let request = proxy
            .print(None, title, &reopened, Some(prepared.token), true)
            .await
            .map_err(|e| e.to_string())?;
        match request.response() {
            Ok(()) => Ok(true),
            Err(e) if cancelled(&e) => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    })
}

/// One-page PDF: the image (alpha flattened on white, JPEG-compressed) fitted and centred
/// inside the margins.
pub fn pdf(pixels: &RgbaImage, page: Page) -> Result<Vec<u8>, String> {
    let (width, height) = pixels.dimensions();
    if width == 0 || height == 0 {
        return Err("Imagem vazia.".into());
    }
    let mut rgb = image::RgbImage::new(width, height);
    for (out, p) in rgb.pixels_mut().zip(pixels.pixels()) {
        let alpha = u16::from(p[3]);
        *out = image::Rgb(std::array::from_fn(|i| {
            ((u16::from(p[i]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        }));
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;

    let [top, right, bottom, left] = page.margins.map(|m| m * POINTS_PER_MM);
    let (page_w, page_h) = (page.width * POINTS_PER_MM, page.height * POINTS_PER_MM);
    let (area_w, area_h) = ((page_w - left - right).max(1.0), (page_h - top - bottom).max(1.0));
    let scale = (area_w / f64::from(width)).min(area_h / f64::from(height));
    let (draw_w, draw_h) = (f64::from(width) * scale, f64::from(height) * scale);
    let (x, y) = (left + (area_w - draw_w) / 2.0, bottom + (area_h - draw_h) / 2.0);
    let contents = format!("q {draw_w:.3} 0 0 {draw_h:.3} {x:.3} {y:.3} cm /Im0 Do Q\n");

    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |out: &mut Vec<u8>, head: String, stream: Option<&[u8]>| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{head}\n", offsets.len()).as_bytes());
        if let Some(stream) = stream {
            out.extend_from_slice(b"stream\n");
            out.extend_from_slice(stream);
            out.extend_from_slice(b"\nendstream\n");
        }
        out.extend_from_slice(b"endobj\n");
    };
    object(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into(), None);
    object(&mut out, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), None);
    object(
        &mut out,
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.3} {page_h:.3}] \
             /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"
        ),
        None,
    );
    object(
        &mut out,
        format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
            jpeg.len()
        ),
        Some(&jpeg),
    );
    object(&mut out, format!("<< /Length {} >>", contents.len()), Some(contents.as_bytes()));
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1)
            .as_bytes(),
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_has_valid_xref_and_fits_the_image_inside_the_margins() {
        let pixels = RgbaImage::from_pixel(400, 200, image::Rgba([10, 20, 30, 128]));
        let pdf = pdf(&pixels, Page::default()).unwrap();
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
    #[test]
    fn empty_image_is_rejected() {
        assert!(pdf(&RgbaImage::new(0, 0), Page::default()).is_err());
    }
}
