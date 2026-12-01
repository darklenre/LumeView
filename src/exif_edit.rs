//! Changes to EXIF metadata of JPEG files: the date and time (set, shifted or taken from the
//! file), created when the file has no EXIF, and the GPS position for map links.

use crate::{
    error::{Error, Result},
    jpeg_meta,
};
use chrono::{Duration, NaiveDateTime};
use exif::{Field, In, Tag, Value};

const FORMAT: &str = "%Y:%m:%d %H:%M:%S";
const DATE_TAGS: [Tag; 3] = [Tag::DateTime, Tag::DateTimeOriginal, Tag::DateTimeDigitized];

/// How the date and time change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DateChange {
    Set(NaiveDateTime),
    Shift(Duration),
}

/// Parses "YYYY:MM:DD HH:MM:SS", also with dashes or slashes in the date.
pub fn parse_date(text: &str) -> Option<NaiveDateTime> {
    let normalized: String = text
        .trim()
        .chars()
        .enumerate()
        .map(|(i, c)| if i < 10 && (c == '-' || c == '/') { ':' } else { c })
        .collect();
    NaiveDateTime::parse_from_str(&normalized, FORMAT).ok()
}

/// The EXIF date taken of `jpeg` (or its plain date), if any.
pub fn date_taken(jpeg: &[u8]) -> Option<NaiveDateTime> {
    let exif = exif::Reader::new().read_raw(jpeg_meta::exif(jpeg)?).ok()?;
    [Tag::DateTimeOriginal, Tag::DateTime].iter().find_map(|tag| {
        let field = exif.get_field(*tag, In::PRIMARY)?;
        match &field.value {
            Value::Ascii(values) => values
                .first()
                .and_then(|v| NaiveDateTime::parse_from_str(&String::from_utf8_lossy(v), FORMAT).ok()),
            _ => None,
        }
    })
}

/// `jpeg` with its EXIF dates changed by `change`. Dates already present are replaced in place,
/// keeping every other field; a file without EXIF (or without a date taken) gets one.
/// Returns the new bytes and the new date taken.
pub fn change_dates(jpeg: &[u8], change: DateChange) -> Result<(Vec<u8>, NaiveDateTime)> {
    let apply = |old: Option<NaiveDateTime>| -> Result<NaiveDateTime> {
        match change {
            DateChange::Set(date) => Ok(date),
            DateChange::Shift(by) => old
                .map(|d| d + by)
                .ok_or(Error::Message("This image has no date to shift. Set a date instead.")),
        }
    };
    let tiff = jpeg_meta::exif(jpeg);
    let parsed = tiff.as_ref().and_then(|t| exif::Reader::new().read_raw(t.clone()).ok());
    let dates: Vec<(Tag, NaiveDateTime)> = parsed
        .as_ref()
        .map(|exif| {
            DATE_TAGS
                .iter()
                .filter_map(|tag| {
                    let field = exif.get_field(*tag, In::PRIMARY)?;
                    let Value::Ascii(values) = &field.value else {
                        return None;
                    };
                    let text = String::from_utf8_lossy(values.first()?).into_owned();
                    Some((*tag, NaiveDateTime::parse_from_str(&text, FORMAT).ok()?))
                })
                .collect()
        })
        .unwrap_or_default();
    let taken = dates.iter().find(|(tag, _)| *tag == Tag::DateTimeOriginal).map(|(_, d)| *d);
    if let (Some(mut tiff), Some(_)) = (tiff.clone(), taken) {
        let mut new_taken = None;
        for (tag, old) in &dates {
            let new = apply(Some(*old))?;
            jpeg_meta::replace_date(
                &mut tiff,
                &old.format(FORMAT).to_string(),
                &new.format(FORMAT).to_string(),
            );
            if *tag == Tag::DateTimeOriginal {
                new_taken = Some(new);
            }
        }
        let new_taken =
            new_taken.ok_or(Error::Message("This image has no date to shift. Set a date instead."))?;
        return Ok((jpeg_meta::set_exif(jpeg, &tiff)?, new_taken));
    }
    // No date taken to replace in place: write the EXIF again with the dates added.
    let new = apply(dates.first().map(|(_, d)| *d))?;
    let text = new.format(FORMAT).to_string();
    let mut fields: Vec<Field> = parsed
        .map(|exif| {
            exif.fields()
                .filter(|f| {
                    f.ifd_num == In::PRIMARY
                        && !DATE_TAGS.contains(&f.tag)
                        && f.tag != Tag::MakerNote
                        && !matches!(f.value, Value::Unknown(..))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for tag in DATE_TAGS {
        fields.push(Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![text.clone().into_bytes()]),
        });
    }
    let mut writer = exif::experimental::Writer::new();
    for field in &fields {
        writer.push_field(field);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    writer.write(&mut out, false).map_err(|e| Error::Other(e.to_string()))?;
    Ok((jpeg_meta::set_exif(jpeg, &out.into_inner())?, new))
}

/// The GPS position of `jpeg` in decimal degrees (latitude, longitude), if recorded.
pub fn gps(jpeg: &[u8]) -> Option<(f64, f64)> {
    let exif = exif::Reader::new().read_raw(jpeg_meta::exif(jpeg)?).ok()?;
    let degrees = |tag: Tag, reference: Tag, negative: u8| -> Option<f64> {
        let Value::Rational(parts) = &exif.get_field(tag, In::PRIMARY)?.value else {
            return None;
        };
        let value = parts.iter().take(3).zip([1.0, 60.0, 3600.0]).map(|(r, d)| r.to_f64() / d).sum::<f64>();
        let sign = match &exif.get_field(reference, In::PRIMARY)?.value {
            Value::Ascii(v) if v.first().and_then(|s| s.first()) == Some(&negative) => -1.0,
            _ => 1.0,
        };
        Some(value * sign)
    };
    Some((
        degrees(Tag::GPSLatitude, Tag::GPSLatitudeRef, b'S')?,
        degrees(Tag::GPSLongitude, Tag::GPSLongitudeRef, b'W')?,
    ))
}

/// Map services and the address of a position on each.
pub fn map_links(latitude: f64, longitude: f64) -> [(&'static str, String); 4] {
    [
        ("OpenStreetMap", format!("https://www.openstreetmap.org/?mlat={latitude:.6}&mlon={longitude:.6}#map=16/{latitude:.6}/{longitude:.6}")),
        ("Google Maps", format!("https://www.google.com/maps?q={latitude:.6},{longitude:.6}")),
        ("Bing Maps", format!("https://www.bing.com/maps?cp={latitude:.6}~{longitude:.6}&lvl=16&sp=point.{latitude:.6}_{longitude:.6}")),
        ("GeoHack", format!("https://geohack.toolforge.org/geohack.php?params={latitude:.6};{longitude:.6}")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(fields: &[Field]) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(8, 8, image::Rgb([1, 2, 3]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
            .unwrap();
        if fields.is_empty() {
            return bytes;
        }
        let mut writer = exif::experimental::Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut tiff = std::io::Cursor::new(Vec::new());
        writer.write(&mut tiff, false).unwrap();
        jpeg_meta::set_exif(&bytes, tiff.get_ref()).unwrap()
    }

    fn ascii(tag: Tag, text: &str) -> Field {
        Field { tag, ifd_num: In::PRIMARY, value: Value::Ascii(vec![text.as_bytes().to_vec()]) }
    }

    #[test]
    fn dates_shift_in_place_and_keep_other_fields() {
        let file = jpeg(&[
            ascii(Tag::Make, "Cam"),
            ascii(Tag::DateTimeOriginal, "2020:02:28 23:30:00"),
            ascii(Tag::DateTime, "2020:02:28 23:30:00"),
        ]);
        let (changed, taken) = change_dates(&file, DateChange::Shift(Duration::hours(1))).unwrap();
        assert_eq!(taken.to_string(), "2020-02-29 00:30:00");
        assert_eq!(date_taken(&changed), Some(taken));
        let exif = exif::Reader::new().read_raw(jpeg_meta::exif(&changed).unwrap()).unwrap();
        assert!(exif.get_field(Tag::Make, In::PRIMARY).is_some());
    }

    #[test]
    fn a_file_without_exif_gets_a_date() {
        let date = parse_date("2023-07-14 09:08:07").unwrap();
        let (changed, taken) = change_dates(&jpeg(&[]), DateChange::Set(date)).unwrap();
        assert_eq!(taken, date);
        assert_eq!(date_taken(&changed), Some(date));
        assert!(change_dates(&jpeg(&[]), DateChange::Shift(Duration::days(1))).is_err());
    }

    #[test]
    fn gps_is_read_in_decimal_degrees() {
        let rational = |n: u32, d: u32| exif::Rational { num: n, denom: d };
        let file = jpeg(&[
            Field {
                tag: Tag::GPSLatitudeRef,
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"S".to_vec()]),
            },
            Field {
                tag: Tag::GPSLatitude,
                ifd_num: In::PRIMARY,
                value: Value::Rational(vec![rational(22, 1), rational(54, 1), rational(0, 1)]),
            },
            Field {
                tag: Tag::GPSLongitudeRef,
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"W".to_vec()]),
            },
            Field {
                tag: Tag::GPSLongitude,
                ifd_num: In::PRIMARY,
                value: Value::Rational(vec![rational(43, 1), rational(12, 1), rational(36, 1)]),
            },
        ]);
        let (lat, lon) = gps(&file).unwrap();
        assert!((lat + 22.9).abs() < 1e-9 && (lon + 43.21).abs() < 1e-9);
        assert!(map_links(lat, lon)[0].1.contains("mlat=-22.900000"));
        assert_eq!(
            parse_date("2020/01/02 03:04:05").map(|d| d.to_string()).as_deref(),
            Some("2020-01-02 03:04:05")
        );
        assert_eq!(parse_date("yesterday"), None);
    }
}
