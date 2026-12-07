//! In-memory edits, crop selection, undo and redo, and lossless JPEG rotation.

use crate::{
    app::{
        dialogs::{self, Dialog, Geometry, GeometryOperation},
        messages::Message,
        App,
    },
    backend, effects,
    error::{self, Error},
    model::Crop,
};
use eframe::egui::{self, Vec2};
use image::RgbaImage;
use std::sync::Arc;

impl App {
    pub(crate) fn rotate_lossless(&mut self, degrees: u16) {
        if self.background.busy
            || self.document.loading.is_some()
            || self.edits.dirty
            || self.document.jpeg.is_none()
        {
            return;
        }
        let Some(path) = self.document.path.clone() else {
            return;
        };
        self.background.busy = true;
        self.background.saves.begin();
        self.background
            .jobs
            .spawn(move || Message::Lossless(backend::save_lossless_rotation(&path, degrees)));
    }
    pub(crate) fn invert_crop_ratio(&mut self) {
        if self.document.image.is_none() || self.background.busy || self.chrome.fullscreen {
            return;
        }
        let Some(crop) = self.edits.selection else {
            return;
        };
        self.edits.drag_start = None;
        if let Some(ratio) = self.edits.ratio {
            self.begin_crop(Some(ratio.recip()), self.edits.lossless);
        } else {
            let (width, height) = self.dimensions();
            self.edits.selection = Some(crop.invert_ratio(width, height));
            self.align_selection();
        }
    }
    pub(crate) fn begin_crop(&mut self, ratio: Option<f32>, lossless: bool) {
        if self.document.image.is_none() || self.background.busy || self.chrome.fullscreen {
            return;
        }
        if lossless {
            if self.edits.dirty {
                self.fail(Error::Message(
                    "Lossless JPEG selections require the unedited original. Reload with F5.",
                ));
                return;
            }
            match self.document.jpeg {
                None => {
                    self.fail(Error::Message("Lossless selections are available only for JPEG files."));
                    return;
                }
                Some(j) if j.orientation != 1 => {
                    self.fail(Error::Message("Lossless JPEG selections require normal EXIF orientation (1). Use a regular selection."));
                    return;
                }
                _ => {}
            }
        }
        let (w, h) = self.dimensions();
        self.edits.ratio = ratio.map(|r| if r < 0.0 { w as f32 / h as f32 } else { r });
        self.edits.lossless = lossless;
        self.edits.selection = Some(Crop::centered(w, h, self.edits.ratio));
        self.align_selection();
        self.toast(if lossless {
            "Lossless JPEG selection: Enter or Ctrl+Y saves a copy in the same folder; Esc cancels."
        } else {
            "Selection: Enter or Ctrl+Y applies in memory; Esc cancels."
        });
    }
    pub(crate) fn align_selection(&mut self) {
        let (w, h) = self.dimensions();
        if let Some(c) = self.edits.selection {
            self.edits.selection = Some(if self.edits.lossless {
                self.document.jpeg.map(|j| c.aligned(w, h, j.mcu)).unwrap_or(c.bounded(w, h))
            } else {
                c.bounded(w, h)
            });
        }
    }
    pub(crate) fn select_entire_image(&mut self) {
        let (w, h) = self.dimensions();
        let entire = Crop { x: 0, y: 0, w, h };
        self.edits.selection = if self.edits.selection == Some(entire) { None } else { Some(entire) };
    }
    /// Applies `effect` in the background, inside the selection when there is one; the
    /// selection stays.
    pub(crate) fn apply_effect(&mut self, effect: effects::Effect) {
        if self.background.busy || self.document.image.is_none() {
            return;
        }
        let area = self.selection_area();
        if matches!(effect, effects::Effect::RedEye(_)) && area.is_none() {
            self.toast("Select the eyes first, then apply red-eye reduction.");
            return;
        }
        self.edits.reselect = area.as_ref().map(|a| a.crop);
        self.start_pixel_edit(move |source| Ok(effects::apply_in(source, effect, area)));
    }
    /// Applies `effect` with the settings last used in the Effects dialog.
    pub(crate) fn apply_last_effect(&mut self, effect: effects::Effect) {
        let last = self.edits.effects[effects::position(&self.edits.effects, effect)];
        self.apply_effect(last);
    }
    /// Opens the transform dialog on the operation at `selected` in its catalog.
    pub(crate) fn geometry_dialog(&mut self, selected: usize) {
        if let Some(image) = self.document.image.as_ref().filter(|_| !self.background.busy) {
            self.feedback.dialog =
                Some(Dialog::Geometry(Box::new(Geometry::new(image, self.edits.geometry.clone(), selected))));
        }
    }
    /// Starts straighten mode: the next drag on the image gives the line to level.
    pub(crate) fn start_straighten(&mut self) {
        self.edits.straighten = true;
        self.edits.selection = None;
        self.toast("Drag along a line that should be horizontal or vertical; Esc cancels.");
    }
    /// Ends straighten mode with the line from `a` to `b` in screen points and opens Fine
    /// rotation with the angle that levels it.
    pub(crate) fn finish_straighten(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.edits.straighten = false;
        let degrees = crate::geometry::straighten_angle(a, b);
        if let GeometryOperation::Rotate(rotation) = &mut self.edits.geometry[dialogs::geometry::ROTATION] {
            rotation.degrees = (degrees * 10.0).round() / 10.0;
        }
        self.geometry_dialog(dialogs::geometry::ROTATION);
    }
    /// Opens the Effects dialog on the effect of the same kind as `effect`.
    pub(crate) fn effect_dialog(&mut self, effect: effects::Effect) {
        let region = self.selection_area().filter(|a| !a.inverted).map(|a| a.crop);
        if let Some(image) = &self.document.image {
            let selected = effects::position(&self.edits.effects, effect);
            self.feedback.dialog = Some(Dialog::Effect(Box::new(effects::Adjustment::new(
                image,
                region,
                self.edits.effects.clone(),
                selected,
            ))));
        }
    }
    /// Runs `edit` on the image in the background; the result becomes the next undo step.
    pub(crate) fn start_pixel_edit(
        &mut self,
        edit: impl FnOnce(&RgbaImage) -> error::Result<RgbaImage> + Send + 'static,
    ) {
        if self.background.busy {
            return;
        }
        let Some(source) = self.document.image.clone() else {
            return;
        };
        self.background.busy = true;
        self.background.jobs.spawn(move || {
            let result = edit(&source);
            Message::Painted(source, result)
        });
    }
    pub(crate) fn edit(&mut self, ctx: &egui::Context, f: impl FnOnce(&RgbaImage) -> RgbaImage) {
        self.animation.stop();
        self.animation.generation = self.animation.generation.wrapping_add(1);
        if self.background.busy {
            return;
        }
        if let Some(im) = self.document.image.take() {
            let new = f(&im);
            self.edits.history.push((im, self.edits.dirty));
            trim_history(&mut self.edits.history, HISTORY_BYTES);
            self.edits.redo.clear();
            self.document.image = Some(Arc::new(new));
            self.edits.dirty = true;
            self.edits.selection = None;
            self.view.pan = Vec2::ZERO;
            self.update_texture(ctx);
        }
    }
    pub(crate) fn commit_paint(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
        let dimensions = pixels.dimensions();
        if let Some(old) = self.document.image.replace(Arc::new(pixels)) {
            // A new canvas size invalidates the pan of the old one.
            if old.dimensions() != dimensions {
                self.view.pan = Vec2::ZERO;
            }
            self.edits.history.push((old, self.edits.dirty));
            trim_history(&mut self.edits.history, HISTORY_BYTES);
        }
        self.edits.redo.clear();
        self.edits.dirty = true;
        self.edits.selection = None;
        self.animation.stop();
        self.animation.generation = self.animation.generation.wrapping_add(1);
        self.update_texture(ctx);
    }
    pub(crate) fn apply_crop(&mut self, ctx: &egui::Context) {
        if self.chrome.fullscreen {
            return;
        }
        let Some(c) = self.edits.selection else {
            return;
        };
        if self.background.busy {
            return;
        }
        if self.edits.lossless {
            let Some(p) = self.document.path.clone() else {
                return;
            };
            self.background.busy = true;
            self.background.saves.begin();
            self.background.jobs.spawn(move || Message::Lossless(backend::save_lossless_crop(&p, c)));
        } else {
            self.edit(ctx, |im| image::imageops::crop_imm(im, c.x, c.y, c.w, c.h).to_image());
        }
    }
    pub(crate) fn undo(&mut self, ctx: &egui::Context) {
        if self.background.busy {
            return;
        }
        if let Some((im, dirty)) = self.edits.history.pop() {
            if let Some(current) = self.document.image.replace(im) {
                self.edits.redo.push((current, self.edits.dirty));
            }
            self.edits.dirty = dirty;
            self.edits.selection = None;
            self.update_texture(ctx);
        } else if self
            .document
            .file_undo
            .as_ref()
            .map(|u| Some(&u.path) == self.document.path.as_ref())
            .unwrap_or(false)
        {
            let undo = self.document.file_undo.take().unwrap();
            self.background.busy = true;
            self.background.saves.begin();
            self.background.jobs.spawn(move || {
                Message::Restore(undo.restore().and_then(|p| backend::load(&p).map(|im| (p, im))))
            });
        }
    }
    pub(crate) fn redo(&mut self, ctx: &egui::Context) {
        if let Some((im, dirty)) = self.edits.redo.pop() {
            if let Some(current) = self.document.image.replace(im) {
                self.edits.history.push((current, self.edits.dirty));
            }
            self.edits.dirty = dirty;
            self.edits.selection = None;
            self.update_texture(ctx);
        }
    }
}

/// Most undo steps kept in memory.
const HISTORY_STEPS: usize = 8;
/// Pixel bytes the undo steps may hold together.
const HISTORY_BYTES: usize = 256 * 1024 * 1024;

/// Drops the oldest undo steps while there are more than `HISTORY_STEPS` or their pixels take more
/// than `max_bytes`. The newest step is always kept.
fn trim_history(history: &mut Vec<(Arc<RgbaImage>, bool)>, max_bytes: usize) {
    while history.len() > 1
        && (history.len() > HISTORY_STEPS
            || history.iter().map(|(im, _)| im.as_raw().len()).sum::<usize>() > max_bytes)
    {
        history.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One undo step: a `side` × `side` image whose first pixel holds `id`.
    fn step(id: u8, side: u32) -> (Arc<RgbaImage>, bool) {
        let mut im = RgbaImage::new(side, side);
        im.get_pixel_mut(0, 0)[0] = id;
        (Arc::new(im), id.is_multiple_of(2))
    }

    fn ids(history: &[(Arc<RgbaImage>, bool)]) -> Vec<u8> {
        history.iter().map(|(im, _)| im.get_pixel(0, 0)[0]).collect()
    }

    #[test]
    fn history_keeps_the_newest_steps_up_to_the_step_limit() {
        let mut history: Vec<_> = (0..10).map(|id| step(id, 1)).collect();
        trim_history(&mut history, HISTORY_BYTES);
        assert_eq!(ids(&history), [2, 3, 4, 5, 6, 7, 8, 9]);
        assert!(history[0].1);
        let mut short: Vec<_> = (0..3).map(|id| step(id, 1)).collect();
        trim_history(&mut short, HISTORY_BYTES);
        assert_eq!(ids(&short), [0, 1, 2]);
    }

    #[test]
    fn history_drops_the_oldest_steps_beyond_the_byte_budget() {
        // Each 4 × 4 step holds 64 bytes.
        let mut history: Vec<_> = (0..4).map(|id| step(id, 4)).collect();
        trim_history(&mut history, 128);
        assert_eq!(ids(&history), [2, 3]);
        let mut exact: Vec<_> = (0..2).map(|id| step(id, 4)).collect();
        trim_history(&mut exact, 128);
        assert_eq!(ids(&exact), [0, 1]);
    }

    #[test]
    fn history_keeps_one_step_larger_than_the_budget() {
        let mut history = vec![step(0, 4), step(1, 8)];
        trim_history(&mut history, 16);
        assert_eq!(ids(&history), [1]);
        let mut empty = Vec::new();
        trim_history(&mut empty, 0);
        assert!(empty.is_empty());
    }
}
