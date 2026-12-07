//! Selection commands of the Edit menu: cut, paste into or beside the image, strips, automatic
//! border cropping, the visible area, the last selection, and saving the selection.

use crate::{
    app::{
        dialogs::{CustomSelection, Dialog, PendingAction},
        messages::Message,
        App,
    },
    backend::{self, Format},
    error::{Error, Result},
    model::Crop,
    platform,
    selection::{self, Area, Side},
};
use eframe::egui;
use image::{Rgba, RgbaImage};

/// Tolerance of Auto crop borders, per channel.
const AUTO_CROP_TOLERANCE: u8 = 16;

impl App {
    /// The selection as the area that effects and fills act on, unless it is a lossless JPEG
    /// selection.
    pub(crate) fn selection_area(&self) -> Option<Area> {
        self.edits.selection.filter(|_| !self.edits.lossless).map(|crop| {
            let mut area = self.shaped(crop);
            area.inverted = self.edits.inverted;
            area
        })
    }
    /// The selection shape over `crop`, with the freehand outline drawn for it.
    pub(crate) fn shaped(&self, crop: Crop) -> Area {
        let outline = self.edits.outline.as_ref().filter(|(owner, _)| *owner == crop).map(|(_, o)| &**o);
        Area::new(crop, self.settings.selection_shape, false, outline)
    }
    /// The colour that Cut leaves behind: the screen colour of the viewer.
    fn background_color(&self) -> Rgba<u8> {
        let [r, g, b] = self.settings.screen_color;
        Rgba([r, g, b, 255])
    }
    fn editable(&self) -> bool {
        self.document.image.is_some() && !self.background.busy && self.document.loading.is_none()
    }
    /// Cut: copies the selection and fills it with the background colour. With `outside`, fills
    /// everything around the selection instead and copies nothing.
    pub(crate) fn cut(&mut self, ctx: &egui::Context, outside: bool) {
        let Some(area) = self.selection_area().filter(|_| self.editable()) else {
            return;
        };
        let area = if outside { area.inverse() } else { area };
        if !outside {
            self.clipboard_copy();
        }
        let color = self.background_color();
        let selection = self.edits.selection;
        self.edit(ctx, |image| selection::fill(image, &area, color));
        self.edits.selection = selection;
    }
    /// The image on the clipboard.
    fn clipboard_image(&mut self) -> Result<RgbaImage> {
        let image =
            arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_image()).map_err(|error| {
                match error {
                    arboard::Error::ContentNotAvailable => {
                        Error::Message("There is no image on the clipboard.")
                    }
                    _ => Error::Message("Could not access the clipboard."),
                }
            })?;
        RgbaImage::from_raw(image.width as u32, image.height as u32, image.bytes.into_owned())
            .ok_or(Error::Message("There is no image on the clipboard."))
    }
    /// Stretches the clipboard image over the selection.
    pub(crate) fn paste_into_selection(&mut self, ctx: &egui::Context) {
        let Some(crop) = self.edits.selection.filter(|_| self.editable()) else {
            return;
        };
        match self.clipboard_image() {
            Ok(pasted) => {
                self.edit(ctx, |image| selection::paste_into(image, &pasted, crop));
                self.edits.selection = Some(crop);
            }
            Err(error) => self.fail(error),
        }
    }
    /// Paste special: places the clipboard image beside the image, on `side`.
    pub(crate) fn paste_beside(&mut self, ctx: &egui::Context, side: Side) {
        if !self.editable() {
            return;
        }
        let color = self.background_color();
        match self.clipboard_image() {
            Ok(pasted) => self.edit(ctx, |image| selection::paste_beside(image, &pasted, side, color)),
            Err(error) => self.fail(error),
        }
    }
    /// Removes the rows (or, when `vertical`, the columns) that the selection spans.
    pub(crate) fn remove_strip(&mut self, ctx: &egui::Context, vertical: bool) {
        let Some(crop) = self.edits.selection.filter(|_| self.editable()) else {
            return;
        };
        self.edit(ctx, |image| selection::remove_strip(image, crop, vertical));
    }
    /// Inserts a strip of the background colour as wide or tall as the selection, at its position.
    pub(crate) fn insert_strip(&mut self, ctx: &egui::Context, vertical: bool) {
        let Some(crop) = self.edits.selection.filter(|_| self.editable()) else {
            return;
        };
        let color = self.background_color();
        self.edit(ctx, |image| selection::insert_strip(image, crop, vertical, color));
    }
    /// Auto crop borders: crops away a uniform border, or with `show_only` just selects what
    /// would remain.
    pub(crate) fn auto_crop(&mut self, ctx: &egui::Context, show_only: bool) {
        if !self.editable() {
            return;
        }
        let Some(crop) =
            self.document.image.as_ref().and_then(|image| selection::auto_crop(image, AUTO_CROP_TOLERANCE))
        else {
            self.toast("No uniform border found.");
            return;
        };
        if show_only {
            self.edits.lossless = false;
            self.edits.selection = Some(crop);
        } else {
            self.edit(ctx, |image| {
                image::imageops::crop_imm(image, crop.x, crop.y, crop.w, crop.h).to_image()
            });
        }
    }
    /// Crops the image to the part visible in the window at the current zoom.
    pub(crate) fn crop_visible(&mut self, ctx: &egui::Context) {
        if !self.editable() {
            return;
        }
        let shown = self.view.shown;
        let visible = shown.intersect(self.view.canvas);
        if visible.width() <= 0.0 || visible.height() <= 0.0 || shown.width() <= 0.0 {
            return;
        }
        let (vw, vh) = self.view_dimensions();
        let to_pixels =
            |offset: f32, extent: f32, size: u32| ((offset / extent) * size as f32).round() as u32;
        let x = to_pixels(visible.min.x - shown.min.x, shown.width(), vw);
        let y = to_pixels(visible.min.y - shown.min.y, shown.height(), vh);
        let right = to_pixels(visible.max.x - shown.min.x, shown.width(), vw).min(vw);
        let bottom = to_pixels(visible.max.y - shown.min.y, shown.height(), vh).min(vh);
        let view_crop = Crop { x, y, w: right.saturating_sub(x).max(1), h: bottom.saturating_sub(y).max(1) };
        let crop = self.view.rotation.inverse().crop(view_crop, self.dimensions());
        if crop == (Crop { x: 0, y: 0, w: self.dimensions().0, h: self.dimensions().1 }) {
            return;
        }
        self.edit(ctx, |image| image::imageops::crop_imm(image, crop.x, crop.y, crop.w, crop.h).to_image());
    }
    /// Grows the selection to the largest rectangle of its aspect ratio and centres it.
    pub(crate) fn maximize_selection(&mut self) {
        if let Some(crop) = self.edits.selection {
            let (w, h) = self.dimensions();
            self.edits.selection = Some(selection::maximize(crop, w, h));
            self.align_selection();
        }
    }
    /// Selects again the most recent selection.
    pub(crate) fn restore_selection(&mut self) {
        if let Some(crop) = self.edits.last_selection.filter(|_| self.document.image.is_some()) {
            self.edits.lossless = false;
            self.edits.selection = Some(crop);
            self.align_selection();
        }
    }
    pub(crate) fn custom_selection_dialog(&mut self) {
        if self.document.image.is_some() {
            let (w, h) = self.dimensions();
            let current = self.edits.selection.unwrap_or(Crop { x: 0, y: 0, w, h });
            self.feedback.dialog = Some(Dialog::CustomSelection(CustomSelection::new(current)));
        }
    }
    /// Clear display: closes the image without touching the file.
    pub(crate) fn clear_display(&mut self) {
        if self.document.image.is_none() || self.confirm_abandon(PendingAction::Clear) {
            return;
        }
        self.loader.cancel();
        self.animation.stop();
        self.document.loading = None;
        self.document.image = None;
        self.document.texture = None;
        self.document.path = None;
        self.document.file_bytes = None;
        self.document.created = None;
        self.document.book = None;
        self.document.jpeg = None;
        self.document.file_undo = None;
        self.document.files.clear();
        self.document.index = 0;
        self.edits.history.clear();
        self.edits.redo.clear();
        self.edits.selection = None;
        self.edits.lossless = false;
        self.edits.dirty = false;
    }
    /// Save selection as: writes the selection (its shape cut out) to a new file whose format
    /// follows the chosen extension.
    pub(crate) fn save_selection_as(&mut self) {
        let (Some(image), Some(crop)) = (self.document.image.clone(), self.edits.selection) else {
            return;
        };
        if self.background.busy {
            return;
        }
        let stem =
            self.document.path.as_ref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy();
        let mut dialog = platform::file_dialog().set_file_name(format!("{stem}-selection.png"));
        for format in [Format::Png, Format::Jpeg, Format::Webp, Format::Jxl] {
            dialog = dialog.add_filter(format.coder(), &[format.ext()]);
        }
        if let Some(parent) = self.document.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(parent);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let format = Format::from_path(&path).unwrap_or(Format::Png);
        let quality = self.settings.export_quality(format);
        let area = self.shaped(crop);
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || {
            let part = selection::cut_out(&image, &area);
            Message::Export(backend::export(&part, &path, format, quality))
        });
    }
}
