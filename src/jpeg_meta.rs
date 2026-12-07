//! JPEG metadata segments read and written in place: the comment (COM), the JFIF density, EXIF
//! dates and orientation, XMP and IPTC. The compressed image data is never touched.

use crate::error::{Error, Result};

/// One marker segment before the image data: its marker and its payload without the length.
#[derive(Clone, Debug, PartialEq)]
struct Segment {
    marker: u8,
    data: Vec<u8>,
}

const EXIF_HEADER: &[u8] = b"Exif\0\0";
const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const PHOTOSHOP_HEADER: &[u8] = b"Photoshop 3.0\0";

/// The segments of `jpeg` up to the start of scan, and the bytes from it on.
fn split(jpeg: &[u8]) -> Result<(Vec<Segment>, &[u8])> {
    let invalid = || Error::Message("This is not a valid JPEG file.");
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return Err(invalid());
    }
    let mut segments = Vec::new();
    let mut at = 2;
    loop {
        while jpeg.get(at) == Some(&0xFF) && jpeg.get(at + 1) == Some(&0xFF) {
            at += 1;
        }
        let (&first, &marker) = (jpeg.get(at).ok_or_else(invalid)?, jpeg.get(at + 1).ok_or_else(invalid)?);
        if first != 0xFF {
            return Err(invalid());
        }
        if marker == 0xDA {
            return Ok((segments, &jpeg[at..]));
        }
        let length = usize::from(u16::from_be_bytes([
            *jpeg.get(at + 2).ok_or_else(invalid)?,
            *jpeg.get(at + 3).ok_or_else(invalid)?,
        ]));
        let data = jpeg.get(at + 4..at + 2 + length).ok_or_else(invalid)?;
        segments.push(Segment { marker, data: data.to_vec() });
        at += 2 + length;
    }
}

fn join(segments: &[Segment], rest: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![0xFF, 0xD8];
    for segment in segments {
        let length = u16::try_from(segment.data.len() + 2)
            .map_err(|_| Error::Message("A metadata block is larger than JPEG allows (64 KB)."))?;
        out.extend_from_slice(&[0xFF, segment.marker]);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(&segment.data);
    }
    out.extend_from_slice(rest);
    Ok(out)
}

/// The IJG standard luminance quantization table (quality 50), in any order: only its sum is
/// used.
const STANDARD_LUMINANCE: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17,
    22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78,
    87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// The quality (1 to 100) that the luminance quantization table of `jpeg` corresponds to on the
/// IJG scale most encoders use; an estimate for files from other encoders.
pub fn estimate_quality(jpeg: &[u8]) -> Option<u8> {
    let (segments, _) = split(jpeg).ok()?;
    for segment in segments.iter().filter(|s| s.marker == 0xDB) {
        let mut data = segment.data.as_slice();
        while let Some((&info, rest)) = data.split_first() {
            let wide = info >> 4 == 1;
            let size = if wide { 128 } else { 64 };
            let table = rest.get(..size)?;
            if info & 0x0F == 0 {
                let sum: u32 = if wide {
                    table.as_chunks::<2>().0.iter().map(|v| u32::from(u16::from_be_bytes(*v))).sum()
                } else {
                    table.iter().map(|&v| u32::from(v)).sum()
                };
                let standard: u32 = STANDARD_LUMINANCE.iter().map(|&v| u32::from(v)).sum();
                let scale = f64::from(sum) * 100.0 / f64::from(standard);
                let quality = if scale <= 100.0 { (200.0 - scale) / 2.0 } else { 5000.0 / scale };
                return Some(quality.round().clamp(1.0, 100.0) as u8);
            }
            data = &rest[size..];
        }
    }
    None
}

/// The index after the APPn segments that must stay first (JFIF APP0 and EXIF APP1).
fn after_headers(segments: &[Segment]) -> usize {
    segments
        .iter()
        .take_while(|s| s.marker == 0xE0 || (s.marker == 0xE1 && s.data.starts_with(EXIF_HEADER)))
        .count()
}

/// The JPEG comment, if any.
pub fn comment(jpeg: &[u8]) -> Option<String> {
    let (segments, _) = split(jpeg).ok()?;
    segments
        .iter()
        .find(|s| s.marker == 0xFE)
        .map(|s| String::from_utf8_lossy(&s.data).trim_end_matches('\0').to_owned())
}

/// `jpeg` with its comment replaced by `text`, or removed when `text` is empty.
pub fn set_comment(jpeg: &[u8], text: &str) -> Result<Vec<u8>> {
    let (mut segments, rest) = split(jpeg)?;
    segments.retain(|s| s.marker != 0xFE);
    if !text.is_empty() {
        let at = after_headers(&segments);
        segments.insert(at, Segment { marker: 0xFE, data: text.as_bytes().to_vec() });
    }
    join(&segments, rest)
}

/// `jpeg` with a JFIF density of `dpi` dots per inch in both directions.
pub fn set_density(jpeg: &[u8], dpi: u16) -> Result<Vec<u8>> {
    let (mut segments, rest) = split(jpeg)?;
    let [high, low] = dpi.to_be_bytes();
    match segments
        .iter_mut()
        .find(|s| s.marker == 0xE0 && s.data.starts_with(b"JFIF\0") && s.data.len() >= 12)
    {
        Some(jfif) => {
            jfif.data[7] = 1;
            jfif.data[8..12].copy_from_slice(&[high, low, high, low]);
        }
        None => {
            let data = [b'J', b'F', b'I', b'F', 0, 1, 2, 1, high, low, high, low, 0, 0].to_vec();
            segments.insert(0, Segment { marker: 0xE0, data });
        }
    }
    join(&segments, rest)
}

/// The EXIF block (a TIFF structure) of `jpeg`, if any.
pub fn exif(jpeg: &[u8]) -> Option<Vec<u8>> {
    let (segments, _) = split(jpeg).ok()?;
    segments
        .iter()
        .find(|s| s.marker == 0xE1 && s.data.starts_with(EXIF_HEADER))
        .map(|s| s.data[EXIF_HEADER.len()..].to_vec())
}

/// `jpeg` with its EXIF block replaced by `tiff`, or added after the JFIF header.
pub fn set_exif(jpeg: &[u8], tiff: &[u8]) -> Result<Vec<u8>> {
    let (mut segments, rest) = split(jpeg)?;
    let data = [EXIF_HEADER, tiff].concat();
    match segments.iter_mut().find(|s| s.marker == 0xE1 && s.data.starts_with(EXIF_HEADER)) {
        Some(segment) => segment.data = data,
        None => {
            let at = segments.iter().take_while(|s| s.marker == 0xE0).count();
            segments.insert(at, Segment { marker: 0xE1, data });
        }
    }
    join(&segments, rest)
}

/// The XMP packet of `jpeg`, if any.
pub fn xmp(jpeg: &[u8]) -> Option<String> {
    let (segments, _) = split(jpeg).ok()?;
    segments
        .iter()
        .find(|s| s.marker == 0xE1 && s.data.starts_with(XMP_HEADER))
        .map(|s| String::from_utf8_lossy(&s.data[XMP_HEADER.len()..]).into_owned())
}

/// `tiff` (an EXIF block) with every occurrence of the date `old` replaced by `new`; both are
/// 19 characters, "YYYY:MM:DD HH:MM:SS", so the structure keeps its offsets.
pub fn replace_date(tiff: &mut [u8], old: &str, new: &str) -> usize {
    if old.len() != 19 || new.len() != 19 {
        return 0;
    }
    let mut count = 0;
    let mut at = 0;
    while let Some(found) = tiff[at..].windows(19).position(|w| w == old.as_bytes()) {
        let start = at + found;
        tiff[start..start + 19].copy_from_slice(new.as_bytes());
        count += 1;
        at = start + 19;
    }
    count
}

/// Sets the Orientation tag of the first IFD of `tiff` to `value`, when the tag is there.
pub fn set_orientation(tiff: &mut [u8], value: u16) -> bool {
    let little = tiff.starts_with(b"II");
    let read16 = |b: &[u8], at: usize| -> Option<u16> {
        let bytes = [*b.get(at)?, *b.get(at + 1)?];
        Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let read32 = |b: &[u8], at: usize| -> Option<u32> {
        let bytes = [*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, *b.get(at + 3)?];
        Some(if little { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) })
    };
    let Some(ifd) = read32(tiff, 4).map(|o| o as usize) else {
        return false;
    };
    let Some(count) = read16(tiff, ifd) else {
        return false;
    };
    for entry in 0..usize::from(count) {
        let at = ifd + 2 + entry * 12;
        if read16(tiff, at) == Some(0x0112) {
            let bytes = if little { value.to_le_bytes() } else { value.to_be_bytes() };
            if let Some(slot) = tiff.get_mut(at + 8..at + 10) {
                slot.copy_from_slice(&bytes);
                return true;
            }
        }
    }
    false
}

/// IPTC datasets of record 2 that the editor offers, with their names.
pub const IPTC_FIELDS: [(u8, &str); 11] = [
    (5, "Title"),
    (120, "Caption"),
    (80, "Author"),
    (25, "Keywords"),
    (116, "Copyright"),
    (110, "Credit"),
    (115, "Source"),
    (15, "Category"),
    (55, "Date created (YYYYMMDD)"),
    (90, "City"),
    (101, "Country"),
];

/// The IIM datasets of the IPTC block of `jpeg`, as (record, dataset, value).
pub fn iptc(jpeg: &[u8]) -> Vec<(u8, u8, String)> {
    let Ok((segments, _)) = split(jpeg) else {
        return Vec::new();
    };
    let Some(app13) = segments.iter().find(|s| s.marker == 0xED && s.data.starts_with(PHOTOSHOP_HEADER))
    else {
        return Vec::new();
    };
    let Some(block) =
        resources(&app13.data[PHOTOSHOP_HEADER.len()..]).into_iter().find(|(id, _)| *id == 0x0404)
    else {
        return Vec::new();
    };
    let data = block.1;
    let mut out = Vec::new();
    let mut at = 0;
    while at + 5 <= data.len() && data[at] == 0x1C {
        let (record, dataset) = (data[at + 1], data[at + 2]);
        let size = usize::from(u16::from_be_bytes([data[at + 3], data[at + 4]]));
        let Some(value) = data.get(at + 5..at + 5 + size) else {
            break;
        };
        out.push((record, dataset, String::from_utf8_lossy(value).into_owned()));
        at += 5 + size;
    }
    out
}

/// The Photoshop image resources of an APP13 payload, as (id, data).
fn resources(data: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while data.get(at..at + 4) == Some(b"8BIM") {
        let Some(id) = data.get(at + 4..at + 6).map(|b| u16::from_be_bytes([b[0], b[1]])) else {
            break;
        };
        let name_length = usize::from(*data.get(at + 6).unwrap_or(&0));
        // The Pascal name, its length byte included, is padded to an even size.
        let name_size = (name_length + 1 + 1) & !1;
        let size_at = at + 6 + name_size;
        let Some(size) =
            data.get(size_at..size_at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
        else {
            break;
        };
        let Some(value) = data.get(size_at + 4..size_at + 4 + size) else {
            break;
        };
        out.push((id, value.to_vec()));
        at = size_at + 4 + ((size + 1) & !1);
    }
    out
}

/// The record 2 datasets of `existing` (as [`iptc`] reads them) with every dataset that `fields`
/// sets replaced by the values in `fields`; the others are kept.
pub fn merge_iptc(existing: &[(u8, u8, String)], fields: &[(u8, String)]) -> Vec<(u8, String)> {
    let mut merged: Vec<(u8, String)> = existing
        .iter()
        .filter(|(record, dataset, _)| *record == 2 && fields.iter().all(|(d, _)| d != dataset))
        .map(|(_, dataset, value)| (*dataset, value.clone()))
        .collect();
    merged.extend(fields.iter().cloned());
    merged
}

/// `jpeg` with its IPTC record 2 replaced by `fields` (dataset and value; keywords may repeat),
/// written as UTF-8. Other Photoshop resources are kept.
pub fn set_iptc(jpeg: &[u8], fields: &[(u8, String)]) -> Result<Vec<u8>> {
    let (mut segments, rest) = split(jpeg)?;
    let mut iim = Vec::new();
    let mut dataset = |record: u8, number: u8, value: &[u8]| -> Result<()> {
        let size = u16::try_from(value.len())
            .ok()
            .filter(|s| *s < 0x8000)
            .ok_or(Error::Message("An IPTC value is too long."))?;
        iim.extend_from_slice(&[0x1C, record, number]);
        iim.extend_from_slice(&size.to_be_bytes());
        iim.extend_from_slice(value);
        Ok(())
    };
    // Coded character set: UTF-8.
    dataset(1, 90, b"\x1b%G")?;
    dataset(2, 0, &[0, 4])?;
    for (number, value) in fields.iter().filter(|(_, v)| !v.trim().is_empty()) {
        dataset(2, *number, value.trim().as_bytes())?;
    }
    let existing = segments.iter().position(|s| s.marker == 0xED && s.data.starts_with(PHOTOSHOP_HEADER));
    let mut blocks =
        existing.map(|i| resources(&segments[i].data[PHOTOSHOP_HEADER.len()..])).unwrap_or_default();
    blocks.retain(|(id, _)| *id != 0x0404);
    if fields.iter().any(|(_, v)| !v.trim().is_empty()) {
        blocks.push((0x0404, iim));
    }
    let mut data = PHOTOSHOP_HEADER.to_vec();
    for (id, value) in &blocks {
        data.extend_from_slice(b"8BIM");
        data.extend_from_slice(&id.to_be_bytes());
        data.extend_from_slice(&[0, 0]);
        data.extend_from_slice(&(value.len() as u32).to_be_bytes());
        data.extend_from_slice(value);
        if value.len() % 2 == 1 {
            data.push(0);
        }
    }
    match (existing, blocks.is_empty()) {
        (Some(i), true) => {
            segments.remove(i);
        }
        (Some(i), false) => segments[i].data = data,
        (None, true) => {}
        (None, false) => {
            let at = after_headers(&segments);
            segments.insert(at, Segment { marker: 0xED, data });
        }
    }
    join(&segments, rest)
}

/// Simple XMP properties copied to their IPTC counterparts: (XMP element, IPTC dataset).
const XMP_TO_IPTC: [(&str, u8); 8] = [
    ("dc:title", 5),
    ("dc:description", 120),
    ("dc:creator", 80),
    ("dc:rights", 116),
    ("photoshop:Credit", 110),
    ("photoshop:Source", 115),
    ("photoshop:City", 90),
    ("photoshop:Country", 101),
];

/// The text of the first `<element>`, looking inside rdf:Alt / rdf:Seq lists.
fn xmp_value(xmp: &str, element: &str) -> Option<String> {
    let start = xmp.find(&format!("<{element}"))?;
    let after = &xmp[start..];
    let body_start = after.find('>')? + 1;
    let end = after.find(&format!("</{element}>"))?;
    let body = &after[body_start..end];
    let text = match body.find("<rdf:li") {
        Some(li) => {
            let li = &body[li..];
            let open = li.find('>')? + 1;
            &li[open..li.find("</rdf:li>")?]
        }
        None => body,
    };
    let text =
        text.trim().replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    (!text.is_empty()).then_some(text)
}

/// IPTC values found in an XMP packet, including every dc:subject keyword.
pub fn xmp_to_iptc(xmp: &str) -> Vec<(u8, String)> {
    let mut out: Vec<(u8, String)> = XMP_TO_IPTC
        .iter()
        .filter_map(|(element, dataset)| xmp_value(xmp, element).map(|v| (*dataset, v)))
        .collect();
    if let Some(start) = xmp.find("<dc:subject") {
        if let Some(end) = xmp[start..].find("</dc:subject>") {
            let subject = &xmp[start..start + end];
            for piece in subject.split("<rdf:li").skip(1) {
                if let (Some(open), Some(close)) = (piece.find('>'), piece.find("</rdf:li>")) {
                    out.push((25, piece[open + 1..close].trim().to_owned()));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_iptc_keeps_the_fields_not_set() {
        let existing = vec![
            (1, 90, "\x1b%G".to_owned()),
            (2, 5, "Old title".to_owned()),
            (2, 25, "a".to_owned()),
            (2, 25, "b".to_owned()),
            (2, 90, "Rome".to_owned()),
        ];
        let merged = merge_iptc(&existing, &[(25, "c".to_owned()), (80, "Me".to_owned())]);
        assert_eq!(
            merged,
            [
                (5, "Old title".to_owned()),
                (90, "Rome".to_owned()),
                (25, "c".to_owned()),
                (80, "Me".to_owned())
            ]
        );
    }
    #[test]
    fn quality_is_estimated_from_the_quantization_table() {
        let pixels = image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([x as u8 * 4, y as u8 * 4, 90]));
        for quality in [30, 75, 90, 98] {
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
                .encode_image(&pixels)
                .unwrap();
            let estimate = estimate_quality(&jpeg).unwrap();
            assert!(estimate.abs_diff(quality) <= 1, "{quality} estimated as {estimate}");
        }
        assert_eq!(estimate_quality(b"not a jpeg"), None);
    }

    fn tiny_jpeg() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(16, 8, image::Rgb([120, 60, 30]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
            .unwrap();
        bytes
    }

    fn decodes_the_same(a: &[u8], b: &[u8]) {
        let left = image::load_from_memory(a).unwrap().to_rgb8();
        let right = image::load_from_memory(b).unwrap().to_rgb8();
        assert_eq!(left, right);
    }

    #[test]
    fn comment_round_trip_keeps_the_pixels() {
        let jpeg = tiny_jpeg();
        assert_eq!(comment(&jpeg), None);
        let with = set_comment(&jpeg, "Ciao è").unwrap();
        assert_eq!(comment(&with).as_deref(), Some("Ciao è"));
        decodes_the_same(&jpeg, &with);
        let without = set_comment(&with, "").unwrap();
        assert_eq!(comment(&without), None);
    }

    #[test]
    fn density_is_written_in_the_jfif_header() {
        let jpeg = set_density(&tiny_jpeg(), 300).unwrap();
        let (segments, _) = split(&jpeg).unwrap();
        let jfif = segments.iter().find(|s| s.marker == 0xE0).unwrap();
        assert_eq!(&jfif.data[7..12], &[1, 1, 44, 1, 44]);
        decodes_the_same(&tiny_jpeg(), &jpeg);
    }

    #[test]
    fn exif_dates_and_orientation_change_in_place() {
        let fields = [
            exif::Field {
                tag: exif::Tag::Orientation,
                ifd_num: exif::In::PRIMARY,
                value: exif::Value::Short(vec![6]),
            },
            exif::Field {
                tag: exif::Tag::DateTimeOriginal,
                ifd_num: exif::In::PRIMARY,
                value: exif::Value::Ascii(vec![b"2020:01:02 03:04:05".to_vec()]),
            },
        ];
        let mut writer = exif::experimental::Writer::new();
        for field in &fields {
            writer.push_field(field);
        }
        let mut tiff = std::io::Cursor::new(Vec::new());
        writer.write(&mut tiff, false).unwrap();
        let mut tiff = tiff.into_inner();
        assert_eq!(replace_date(&mut tiff, "2020:01:02 03:04:05", "2021:12:31 23:59:58"), 1);
        assert!(set_orientation(&mut tiff, 1));
        let jpeg = set_exif(&tiny_jpeg(), &tiff).unwrap();
        let parsed = exif::Reader::new().read_raw(exif(&jpeg).unwrap()).unwrap();
        assert_eq!(
            parsed.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0),
            Some(1)
        );
        let date = parsed.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).unwrap();
        assert_eq!(date.display_value().to_string(), "2021-12-31 23:59:58");
    }

    #[test]
    fn iptc_round_trip_keeps_utf8_and_repeated_keywords() {
        let fields = vec![
            (5, "Titolo".to_owned()),
            (25, "mare".to_owned()),
            (25, "estate".to_owned()),
            (80, "Zoë".to_owned()),
        ];
        let jpeg = set_iptc(&tiny_jpeg(), &fields).unwrap();
        let read: Vec<(u8, String)> =
            iptc(&jpeg).into_iter().filter(|(r, d, _)| *r == 2 && *d != 0).map(|(_, d, v)| (d, v)).collect();
        assert_eq!(read, fields);
        decodes_the_same(&tiny_jpeg(), &jpeg);
        let cleared = set_iptc(&jpeg, &[]).unwrap();
        assert!(iptc(&cleared).is_empty());
    }

    #[test]
    fn xmp_values_map_to_iptc() {
        let xmp = r#"<x:xmpmeta><rdf:RDF><rdf:Description>
            <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Sunset &amp; sea</rdf:li></rdf:Alt></dc:title>
            <dc:creator><rdf:Seq><rdf:li>Ana</rdf:li></rdf:Seq></dc:creator>
            <dc:subject><rdf:Bag><rdf:li>beach</rdf:li><rdf:li>sun</rdf:li></rdf:Bag></dc:subject>
            <photoshop:City>Lisboa</photoshop:City>
            </rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let values = xmp_to_iptc(xmp);
        assert!(values.contains(&(5, "Sunset & sea".into())));
        assert!(values.contains(&(80, "Ana".into())));
        assert!(values.contains(&(90, "Lisboa".into())));
        assert!(values.contains(&(25, "beach".into())) && values.contains(&(25, "sun".into())));
    }
}
