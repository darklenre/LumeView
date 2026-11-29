//! In-memory edits, crop selection, undo and redo, and lossless JPEG rotation.

use crate::{
    app::{messages::Message, App},
    backend, effects,
    error::Error,
    model::Crop,
};
use eframe::egui::{self, Vec2};
use image::RgbaImage;
use std::sync::Arc;

/// Crop ratio presets with their labels; `-1.0` stands for the original image ratio.
pub(crate) const RATIOS: [(&str, Option<f32>); 7] = [
    ("Livre", None),
    ("1:1", Some(1.0)),
    ("16:9", Some(16.0 / 9.0)),
    ("9:16", Some(9.0 / 16.0)),
    ("10:16", Some(10.0 / 16.0)),
    ("8:16", Some(8.0 / 16.0)),
    ("Original", Some(-1.0)),
];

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
                self.fail(Error::Message("O recorte JPEG sem perdas exige a imagem original, sem edições em memória. Recarregue com F5."));
                return;
            }
            match self.document.jpeg {
                None => {
                    self.fail(Error::Message(
                        "O recorte sem perdas está disponível apenas para arquivos JPEG.",
                    ));
                    return;
                }
                Some(j) if j.orientation != 1 => {
                    self.fail(Error::Message("Esta versão exige JPEG com orientação EXIF normal (1) para crop sem perdas. Use o recorte comum."));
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
            "Recorte JPEG sem perdas: Enter ou Ctrl+Y salva uma cópia na mesma pasta; Esc cancela."
        } else {
            "Recorte: Enter ou Ctrl+Y aplica em memória; Esc cancela."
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
    pub(crate) fn apply_effect(&mut self, effect: effects::Effect) {
        if self.background.busy {
            return;
        }
        let Some(source) = self.document.image.clone() else {
            return;
        };
        self.background.busy = true;
        self.background.jobs.spawn(move || {
            let pixels = effects::apply(&source, effect);
            Message::Painted(source, Ok(pixels))
        });
    }
    pub(crate) fn edit(&mut self, ctx: &egui::Context, f: impl FnOnce(&RgbaImage) -> RgbaImage) {
        self.animation.current = None;
        self.animation.generation = self.animation.generation.wrapping_add(1);
        if self.background.busy {
            return;
        }
        if let Some(im) = self.document.image.take() {
            let new = f(&im);
            self.edits.history.push((im, self.edits.dirty));
            while self.edits.history.len() > 1
                && (self.edits.history.len() > 8
                    || self.edits.history.iter().map(|(im, _)| im.as_raw().len()).sum::<usize>()
                        > 256 * 1024 * 1024)
            {
                self.edits.history.remove(0);
            }
            self.edits.redo.clear();
            self.document.image = Some(Arc::new(new));
            self.edits.dirty = true;
            self.edits.selection = None;
            self.view.pan = Vec2::ZERO;
            self.update_texture(ctx);
        }
    }
    pub(crate) fn commit_paint(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
        if let Some(old) = self.document.image.replace(Arc::new(pixels)) {
            self.edits.history.push((old, self.edits.dirty));
            while self.edits.history.len() > 1
                && (self.edits.history.len() > 8
                    || self.edits.history.iter().map(|(im, _)| im.as_raw().len()).sum::<usize>()
                        > 256 * 1024 * 1024)
            {
                self.edits.history.remove(0);
            }
        }
        self.edits.redo.clear();
        self.edits.dirty = true;
        self.edits.selection = None;
        self.animation.current = None;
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
