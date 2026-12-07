//! A multipage TIFF of rendered pages, which the Shell print dialog prints page by page.
use crate::error::{Error, Result};
use image::RgbaImage;
use std::io::{Seek, Write};

/// Writes `count` images, `render(n)` for page `n`, as one LZW-compressed RGB TIFF with a page
/// per image; each image is rendered and written before the next one.
pub fn write_tiff(
    count: usize,
    mut render: impl FnMut(usize) -> Result<RgbaImage>,
    out: &mut (impl Write + Seek),
) -> Result<()> {
    let failed =
        |e: tiff::TiffError| Error::Detailed { message: "Write the pages to print", detail: e.to_string() };
    let mut encoder = tiff::encoder::TiffEncoder::new(out)
        .map_err(failed)?
        .with_compression(tiff::encoder::Compression::Lzw);
    for n in 0..count {
        let rgb = image::DynamicImage::ImageRgba8(render(n)?).to_rgb8();
        encoder
            .write_image::<tiff::encoder::colortype::RGB8>(rgb.width(), rgb.height(), rgb.as_raw())
            .map_err(failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiff_holds_one_page_per_image() {
        let mut out = std::io::Cursor::new(Vec::new());
        write_tiff(
            3,
            |n| Ok(RgbaImage::from_pixel(4 + n as u32, 2, image::Rgba([n as u8, 0, 0, 255]))),
            &mut out,
        )
        .unwrap();
        out.set_position(0);
        let mut decoder = tiff::decoder::Decoder::new(out).unwrap();
        let mut sizes = vec![decoder.dimensions().unwrap()];
        while decoder.more_images() {
            decoder.next_image().unwrap();
            sizes.push(decoder.dimensions().unwrap());
        }
        assert_eq!(sizes, [(4, 2), (5, 2), (6, 2)]);
    }
}
