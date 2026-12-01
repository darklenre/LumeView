//! Print layout: the image placed on a page of a chosen paper, orientation, size and margins,
//! with an optional header and footer, rendered as one page-sized image for the printer.

use image::{Rgba, RgbaImage};

/// Paper sizes in millimetres.
pub const PAPERS: [(&str, f32, f32); 5] = [
    ("A4", 210.0, 297.0),
    ("A3", 297.0, 420.0),
    ("A5", 148.0, 210.0),
    ("Letter", 215.9, 279.4),
    ("10 × 15 cm", 100.0, 150.0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// Landscape for wide images, portrait for tall ones.
    Auto,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    /// As large as the printable area allows, keeping the proportions.
    Fit,
    /// Fill the printable area, cropping what does not fit.
    Fill,
    /// The image's own size at `dpi` dots per inch.
    Dpi(f32),
    /// A percentage of the fitted size.
    Percent(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub paper: usize,
    pub orientation: Orientation,
    pub scale: Scale,
    /// Margins in millimetres.
    pub margin: f32,
    pub centered: bool,
    /// Resolution of the rendered page.
    pub dpi: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            paper: 0,
            orientation: Orientation::Auto,
            scale: Scale::Fit,
            margin: 10.0,
            centered: true,
            dpi: 300.0,
        }
    }
}

impl Layout {
    /// The page size in pixels for an image of `w`×`h`.
    pub fn page(&self, w: u32, h: u32) -> (u32, u32) {
        let (_, pw, ph) = PAPERS[self.paper.min(PAPERS.len() - 1)];
        let landscape = match self.orientation {
            Orientation::Auto => w > h,
            Orientation::Portrait => false,
            Orientation::Landscape => true,
        };
        let (pw, ph) = if landscape { (ph.max(pw), pw.min(ph)) } else { (pw.min(ph), ph.max(pw)) };
        let px = |mm: f32| (mm / 25.4 * self.dpi).round() as u32;
        (px(pw), px(ph))
    }
    /// The image's rectangle on the page in pixels (x, y, width, height); it can exceed the
    /// printable area for Fill or a large Dpi.
    pub fn placement(&self, w: u32, h: u32) -> (i64, i64, u32, u32) {
        let (page_w, page_h) = self.page(w, h);
        let margin = (self.margin / 25.4 * self.dpi).round() as u32;
        let (area_w, area_h) =
            (page_w.saturating_sub(2 * margin).max(1), page_h.saturating_sub(2 * margin).max(1));
        let fit = (area_w as f32 / w as f32).min(area_h as f32 / h as f32);
        let factor = match self.scale {
            Scale::Fit => fit,
            Scale::Fill => (area_w as f32 / w as f32).max(area_h as f32 / h as f32),
            Scale::Dpi(dpi) => self.dpi / dpi.max(1.0),
            Scale::Percent(percent) => fit * percent / 100.0,
        };
        let (iw, ih) =
            (((w as f32 * factor).round() as u32).max(1), ((h as f32 * factor).round() as u32).max(1));
        let (x, y) = if self.centered {
            (
                i64::from(margin) + (i64::from(area_w) - i64::from(iw)) / 2,
                i64::from(margin) + (i64::from(area_h) - i64::from(ih)) / 2,
            )
        } else {
            (i64::from(margin), i64::from(margin))
        };
        (x, y, iw, ih)
    }
}

/// The page with `image` placed by `layout` and clipped to the margins, and optional `header`
/// and `footer` images (rendered text) centred in the top and bottom margins.
pub fn render(
    image: &RgbaImage,
    layout: &Layout,
    header: Option<&RgbaImage>,
    footer: Option<&RgbaImage>,
) -> RgbaImage {
    let (page_w, page_h) = layout.page(image.width(), image.height());
    let mut page = RgbaImage::from_pixel(page_w, page_h, Rgba([255, 255, 255, 255]));
    let (x, y, w, h) = layout.placement(image.width(), image.height());
    let scaled = image::imageops::resize(image, w, h, image::imageops::FilterType::Lanczos3);
    let margin = (layout.margin / 25.4 * layout.dpi).round() as i64;
    // Clip to the printable area: the part beyond the margins is left out.
    let (left, top) = ((margin - x).max(0) as u32, (margin - y).max(0) as u32);
    let right = (i64::from(w)).min(i64::from(page_w) - margin - x).max(0) as u32;
    let bottom = (i64::from(h)).min(i64::from(page_h) - margin - y).max(0) as u32;
    if right > left && bottom > top {
        let visible = image::imageops::crop_imm(&scaled, left, top, right - left, bottom - top).to_image();
        image::imageops::overlay(&mut page, &visible, x + i64::from(left), y + i64::from(top));
    }
    for (text, at_top) in [(header, true), (footer, false)] {
        if let Some(text) = text {
            let tx = (i64::from(page_w) - i64::from(text.width())) / 2;
            let ty = if at_top {
                (margin - i64::from(text.height())) / 2
            } else {
                i64::from(page_h) - margin + (margin - i64::from(text.height())) / 2
            };
            image::imageops::overlay(&mut page, text, tx, ty);
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_follows_the_image_unless_chosen() {
        let layout = Layout { dpi: 100.0, ..Layout::default() };
        assert_eq!(layout.page(400, 300), (1169, 827));
        assert_eq!(layout.page(300, 400), (827, 1169));
        assert_eq!(
            Layout { orientation: Orientation::Portrait, ..layout.clone() }.page(400, 300),
            (827, 1169)
        );
    }

    #[test]
    fn fit_dpi_and_percent_sizes() {
        let layout = Layout { dpi: 100.0, margin: 10.0, ..Layout::default() };
        // A4 landscape at 100 dpi is 1169 × 827; 10 mm margins leave 1091 × 749.
        assert_eq!(layout.placement(400, 300), (85, 39, 999, 749));
        let at_dpi = Layout { scale: Scale::Dpi(200.0), ..layout.clone() }.placement(400, 300);
        assert_eq!((at_dpi.2, at_dpi.3), (200, 150));
        let half = Layout { scale: Scale::Percent(50.0), centered: false, ..layout }.placement(400, 300);
        assert_eq!(half, (39, 39, 499, 375));
    }

    #[test]
    fn render_clips_to_the_margins_and_places_text() {
        let image = RgbaImage::from_pixel(40, 30, Rgba([200, 0, 0, 255]));
        let layout = Layout { dpi: 50.0, margin: 20.0, scale: Scale::Fill, ..Layout::default() };
        let header = RgbaImage::from_pixel(10, 4, Rgba([0, 0, 255, 255]));
        let page = render(&image, &layout, Some(&header), None);
        let margin = (20.0f32 / 25.4 * 50.0).round() as u32;
        assert_eq!(page.get_pixel(margin - 1, page.height() / 2).0, [255, 255, 255, 255]);
        assert_eq!(page.get_pixel(margin + 1, page.height() / 2).0, [200, 0, 0, 255]);
        assert_eq!(page.get_pixel(page.width() / 2, margin / 2).0, [0, 0, 255, 255]);
    }
}
