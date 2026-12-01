//! Whole-image commands: a new empty image and exporting the image as tiles.

use crate::{
    app::{messages::Message, App},
    backend::{self, Format},
    error::Error,
    geometry, platform,
};
use eframe::egui::{self, Vec2};
use image::{Rgba, RgbaImage};
use std::sync::Arc;

impl App {
    /// Opens the text tool, placed at the selection when there is one.
    pub(crate) fn insert_text(&mut self) {
        if self.document.image.is_some() && !self.background.busy && !self.chrome.fullscreen {
            self.edits.editor.enabled = true;
            self.edits.editor.select_tool(crate::paint::Tool::Text);
        }
    }
    /// Values for the `$` placeholders of the text tool, from the open file.
    pub(crate) fn text_placeholders(&self) -> crate::text_style::Placeholders {
        let path = self.document.path.as_deref();
        let (width, height) = self.dimensions();
        let taken = path
            .and_then(|path| std::fs::File::open(path).ok())
            .and_then(|file| exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok())
            .and_then(|exif| {
                exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
                    .map(|field| field.display_value().to_string())
            })
            .unwrap_or_default();
        crate::text_style::Placeholders {
            file: path
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            folder: path.and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default(),
            width,
            height,
            taken,
        }
    }
    /// Replaces the open image with an empty `w`×`h` one filled with `color`, unsaved and
    /// outside any folder.
    pub(crate) fn new_image(&mut self, ctx: &egui::Context, w: u32, h: u32, color: [u8; 4]) {
        self.loader.cancel();
        self.animation.stop();
        self.document.loading = None;
        self.document.path = None;
        self.document.file_bytes = None;
        self.document.created = None;
        self.document.book = None;
        self.document.files.clear();
        self.document.index = 0;
        self.document.jpeg = None;
        self.document.file_undo = None;
        self.document.image = Some(Arc::new(RgbaImage::from_pixel(w, h, Rgba(color))));
        self.edits.history.clear();
        self.edits.redo.clear();
        self.edits.selection = None;
        self.edits.lossless = false;
        self.edits.dirty = true;
        self.view.pan = Vec2::ZERO;
        self.view.zoom_notice = None;
        self.update_texture(ctx);
    }
    /// Writes the image split into `columns`×`rows` tiles to a folder the user picks, as
    /// `<name>_r<row>_c<column>` files that never replace existing ones.
    pub(crate) fn export_tiles(&mut self, columns: u32, rows: u32, overlap: u32, format: Format) {
        let Some(image) = self.document.image.clone().filter(|_| !self.background.busy) else {
            return;
        };
        let mut dialog = platform::file_dialog();
        if let Some(parent) = self.document.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(parent);
        }
        let Some(folder) = dialog.pick_folder() else {
            return;
        };
        let stem = self
            .document
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map_or_else(|| "image".to_owned(), |s| s.to_string_lossy().into_owned());
        let quality = self.settings.export_quality(format);
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || {
            let crops = geometry::tiles(image.width(), image.height(), columns, rows, overlap);
            let digits = |n: u32| n.to_string().len();
            let (row_digits, column_digits) = (digits(rows), digits(columns));
            for (index, crop) in crops.iter().enumerate() {
                let (row, column) = (index as u32 / columns.max(1) + 1, index as u32 % columns.max(1) + 1);
                let name = format!("{stem}_r{row:0row_digits$}_c{column:0column_digits$}.{}", format.ext());
                let tile = image::imageops::crop_imm(&*image, crop.x, crop.y, crop.w, crop.h).to_image();
                if let Err(error) = backend::export_new(&tile, &folder.join(&name), format, quality) {
                    return Message::Export(Err(Error::Detailed {
                        message: "Export image tiles",
                        detail: format!("{name}: {}", error.user_message()),
                    }));
                }
            }
            Message::Export(Ok(()))
        });
    }
}
