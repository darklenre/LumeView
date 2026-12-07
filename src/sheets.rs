//! Outputs built from a list of images: a contact sheet of thumbnails, an HTML gallery and a
//! slideshow video encoded by ffmpeg.

use crate::{
    backend::{self, checked, command},
    error::{Error, Result},
    publish::{self, Collision},
};
use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};

/// The layout of a contact sheet page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetLayout {
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    pub margin: u32,
    pub spacing: u32,
    /// Height in pixels reserved under each thumbnail for its name; 0 for none.
    pub caption: u32,
    /// Height in pixels reserved at the top for the title; 0 for none.
    pub header: u32,
}

impl SheetLayout {
    /// The size of one cell's thumbnail area.
    pub fn cell(&self) -> (u32, u32) {
        let inner_w = self.width.saturating_sub(2 * self.margin + (self.columns.max(1) - 1) * self.spacing);
        let inner_h =
            self.height.saturating_sub(2 * self.margin + self.header + (self.rows.max(1) - 1) * self.spacing);
        (inner_w / self.columns.max(1), (inner_h / self.rows.max(1)).saturating_sub(self.caption))
    }
    /// The top-left corner of cell `index` on its page.
    pub fn position(&self, index: u32) -> (u32, u32) {
        let (cw, ch) = self.cell();
        let (column, row) = (index % self.columns.max(1), index / self.columns.max(1));
        (
            self.margin + column * (cw + self.spacing),
            self.margin + self.header + row * (ch + self.caption + self.spacing),
        )
    }
    pub fn per_page(&self) -> usize {
        (self.columns.max(1) * self.rows.max(1)) as usize
    }
}

/// Draws `label`, already rendered, centred in the band starting at (`x`, `y`) `width` wide.
fn place_label(page: &mut RgbaImage, label: &RgbaImage, x: u32, y: u32, width: u32) {
    let left = i64::from(x) + (i64::from(width) - i64::from(label.width())) / 2;
    image::imageops::overlay(page, label, left.max(i64::from(x)), i64::from(y));
}

/// Builds the contact sheet pages of `files`. `label` renders a text at a size in pixels, or
/// returns `None` to leave it out. Unreadable images leave an empty cell.
pub fn contact_sheets(
    files: &[PathBuf],
    layout: SheetLayout,
    background: [u8; 4],
    title: &str,
    label: &dyn Fn(&str, f32) -> Option<RgbaImage>,
) -> Vec<RgbaImage> {
    let (cw, ch) = layout.cell();
    let pages = files.len().div_ceil(layout.per_page());
    (0..pages)
        .map(|page_index| {
            let mut page = RgbaImage::from_pixel(layout.width, layout.height, Rgba(background));
            if layout.header > 0 && !title.is_empty() {
                let text = format!("{title} · {}/{}", page_index + 1, pages);
                if let Some(rendered) = label(&text, layout.header as f32 * 0.55) {
                    place_label(
                        &mut page,
                        &rendered,
                        layout.margin,
                        layout.margin,
                        layout.width - 2 * layout.margin,
                    );
                }
            }
            let start = page_index * layout.per_page();
            for (slot, path) in files.iter().skip(start).take(layout.per_page()).enumerate() {
                let (x, y) = layout.position(slot as u32);
                if let Ok(loaded) = backend::load(path) {
                    let thumb = crate::pixels::fit_within(&*loaded.pixels, cw.max(1), ch.max(1));
                    let (tx, ty) = (x + (cw - thumb.width()) / 2, y + (ch - thumb.height()) / 2);
                    image::imageops::overlay(&mut page, &thumb, i64::from(tx), i64::from(ty));
                }
                if layout.caption > 0 {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if let Some(rendered) = label(&name, layout.caption as f32 * 0.6) {
                        place_label(&mut page, &rendered, x, y + ch + layout.caption / 8, cw);
                    }
                }
            }
            page
        })
        .collect()
}

/// Escapes text for HTML.
fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Formats that browsers show directly.
fn browser_format(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "svg")
    })
}

/// Writes an HTML gallery of `files` into `folder`: `index.html`, an `images` folder with each
/// image (copied, or converted to JPEG when browsers cannot show it) and a `thumbs` folder.
/// Existing files are never replaced.
pub fn html_gallery(files: &[PathBuf], folder: &Path, title: &str, thumb: u32) -> Result<()> {
    let images = folder.join("images");
    let thumbs = folder.join("thumbs");
    std::fs::create_dir_all(&images)?;
    std::fs::create_dir_all(&thumbs)?;
    let mut cells = String::new();
    for (index, path) in files.iter().enumerate() {
        let stem = format!("{:04}_{}", index + 1, path.file_stem().unwrap_or_default().to_string_lossy());
        let loaded = backend::load(path)?;
        let image_name = if browser_format(path) {
            let name = format!(
                "{stem}.{}",
                path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
            );
            let staged = publish::stage_in(&images, "")?;
            std::fs::copy(path, staged.path())?;
            publish::publish(staged, &images.join(&name), Collision::Refuse)?;
            name
        } else {
            let name = format!("{stem}.jpg");
            write_jpeg(
                &image::DynamicImage::ImageRgba8((*loaded.pixels).clone()).to_rgb8(),
                &images.join(&name),
                90,
            )?;
            name
        };
        let small = crate::pixels::fit_within(&*loaded.pixels, thumb, thumb);
        let thumb_name = format!("{stem}.jpg");
        write_jpeg(&image::DynamicImage::ImageRgba8(small).to_rgb8(), &thumbs.join(&thumb_name), 85)?;
        let caption = html(&path.file_name().unwrap_or_default().to_string_lossy());
        cells.push_str(&format!(
            "<a href=\"images/{image}\"><img src=\"thumbs/{thumb_name}\" alt=\"{caption}\" loading=\"lazy\"><span>{caption}</span></a>\n",
            image = html(&image_name),
            thumb_name = html(&thumb_name),
        ));
    }
    let page = format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{title}</title>\n<style>body{{margin:0;padding:24px;font:15px system-ui,sans-serif;background:#16181b;color:#e8e8e8}}h1{{font-weight:600}}main{{display:grid;grid-template-columns:repeat(auto-fill,minmax({thumb}px,1fr));gap:16px}}a{{color:inherit;text-decoration:none;display:flex;flex-direction:column;gap:6px;align-items:center}}img{{max-width:100%;border-radius:4px;background:#222}}span{{font-size:13px;opacity:.8;word-break:break-all;text-align:center}}</style></head>\n<body><h1>{title}</h1><main>\n{cells}</main></body></html>\n",
        title = html(title),
    );
    let staged = publish::stage_in(folder, ".html")?;
    std::fs::write(staged.path(), page)?;
    publish::publish(staged, &folder.join("index.html"), Collision::Refuse)
}

fn write_jpeg(pixels: &image::RgbImage, dest: &Path, quality: u8) -> Result<()> {
    let staged = publish::stage_in(dest.parent().unwrap_or(Path::new(".")), ".jpg")?;
    let mut writer = std::io::BufWriter::new(staged.as_file());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality)
        .encode_image(pixels)
        .map_err(|e| Error::Detailed { message: "Write JPEG", detail: e.to_string() })?;
    drop(writer);
    publish::publish(staged, dest, Collision::Refuse)
}

/// The concat list that shows each frame for `seconds`; the last frame is listed twice so that
/// its duration counts.
fn concat_list(frames: &[PathBuf], seconds: &[f32]) -> String {
    let mut list = String::from("ffconcat version 1.0\n");
    for (frame, seconds) in frames.iter().zip(seconds) {
        list.push_str(&format!(
            "file '{}'\nduration {seconds:.3}\n",
            frame.display().to_string().replace('\'', "'\\''")
        ));
    }
    if let Some(last) = frames.last() {
        list.push_str(&format!("file '{}'\n", last.display().to_string().replace('\'', "'\\''")));
    }
    list
}

/// Encodes `files` as an H.264 video `width`×`height` at `dest`, each image shown for its
/// entry of `seconds`, letterboxed on black, with `music` as the sound track (cut at the end of
/// the images). Every image is decoded by LumeView first, so any format it opens works.
pub fn slideshow_video(
    files: &[PathBuf],
    dest: &Path,
    seconds: &[f32],
    (width, height): (u32, u32),
    music: Option<&Path>,
) -> Result<()> {
    if files.is_empty() {
        return Err(Error::Message("Add at least one image."));
    }
    let work = tempfile::tempdir()?;
    let mut frames = Vec::new();
    for (index, path) in files.iter().enumerate() {
        let loaded = backend::load(path)?;
        let frame = work.path().join(format!("{index:05}.png"));
        loaded
            .pixels
            .save_with_format(&frame, image::ImageFormat::Png)
            .map_err(|e| Error::Detailed { message: "Write temporary PNG", detail: e.to_string() })?;
        frames.push(frame);
    }
    let list = work.path().join("frames.txt");
    std::fs::write(&list, concat_list(&frames, seconds))?;
    let staged = publish::stage_in(dest.parent().unwrap_or(Path::new(".")), ".mp4")?;
    let filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black,format=yuv420p"
    );
    let mut ffmpeg = command("ffmpeg");
    ffmpeg.args(["-y", "-v", "error", "-f", "concat", "-safe", "0", "-i"]).arg(&list);
    if let Some(music) = music {
        ffmpeg.arg("-i").arg(music).args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-shortest",
        ]);
    }
    ffmpeg
        .args(["-vf", &filter, "-r", "30", "-c:v", "libx264", "-movflags", "+faststart", "-f", "mp4"])
        .arg(staged.path());
    checked(&mut ffmpeg).map_err(|e| Error::Detailed {
        message: "Could not encode the video. Is ffmpeg installed?",
        detail: e.to_string(),
    })?;
    publish::publish(staged, dest, Collision::Replace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fills_the_page() {
        let layout = SheetLayout {
            width: 1000,
            height: 800,
            columns: 4,
            rows: 3,
            margin: 20,
            spacing: 10,
            caption: 20,
            header: 40,
        };
        let (cw, ch) = layout.cell();
        assert_eq!((cw, ch), (232, 213));
        assert_eq!(layout.position(0), (20, 60));
        assert_eq!(layout.position(5), (20 + 242, 60 + 243));
        let (x, y) = layout.position(11);
        assert!(x + cw <= 980 && y + ch + 20 <= 780);
        assert_eq!(layout.per_page(), 12);
    }

    #[test]
    fn contact_sheets_and_galleries_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<PathBuf> = (0..5)
            .map(|n| {
                let path = dir.path().join(format!("p{n}.png"));
                RgbaImage::from_pixel(60, 40, Rgba([n * 50, 0, 0, 255])).save(&path).unwrap();
                path
            })
            .collect();
        let layout = SheetLayout {
            width: 300,
            height: 200,
            columns: 2,
            rows: 2,
            margin: 10,
            spacing: 5,
            caption: 0,
            header: 0,
        };
        let pages = contact_sheets(&files, layout, [255; 4], "", &|_, _| None);
        assert_eq!(pages.len(), 2);
        let (x, y) = layout.position(1);
        let (cw, ch) = layout.cell();
        assert_eq!(pages[0].get_pixel(x + cw / 2, y + ch / 2).0, [50, 0, 0, 255]);
        let out = dir.path().join("gallery");
        std::fs::create_dir(&out).unwrap();
        html_gallery(&files, &out, "Trip <2024>", 120).unwrap();
        let index = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(index.contains("Trip &lt;2024&gt;") && index.contains("images/0005_p4.png"));
        assert!(out.join("thumbs/0001_p0.jpg").is_file());
        assert!(html_gallery(&files, &out, "again", 120).is_err(), "existing files are kept");
        let list = concat_list(&files[..2], &[2.0, 3.5]);
        assert!(
            list.contains("duration 3.500") && list.ends_with(&format!("file '{}'\n", files[1].display()))
        );
    }

    /// Needs ffmpeg: `cargo test --bin lumeview video_is_encoded -- --ignored`.
    #[test]
    #[ignore]
    fn video_is_encoded() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<PathBuf> = (0..3)
            .map(|n| {
                let path = dir.path().join(format!("v{n}.png"));
                RgbaImage::from_pixel(64, 48, Rgba([0, n * 100, 0, 255])).save(&path).unwrap();
                path
            })
            .collect();
        let video = dir.path().join("show.mp4");
        slideshow_video(&files, &video, &[0.5, 1.0, 0.5], (320, 240), None).unwrap();
        assert!(std::fs::metadata(&video).unwrap().len() > 1000);
        let music = dir.path().join("tone.wav");
        checked(
            command("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=duration=5"]).arg(&music),
        )
        .unwrap();
        let with_music = dir.path().join("music.mp4");
        slideshow_video(&files, &with_music, &[0.5, 1.0, 0.5], (320, 240), Some(&music)).unwrap();
        let streams = checked(
            command("ffprobe")
                .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"])
                .arg(&with_music),
        )
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&streams).lines().collect::<Vec<_>>(), ["video", "audio"]);
    }
}
