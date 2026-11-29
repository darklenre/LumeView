//! Results that background jobs send back to the UI thread, and their handlers.

use super::App;
use crate::{animation, backend, comic, model, platform, t, Dialog, Loaded};
use eframe::egui::{self, Vec2};
use image::RgbaImage;
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    time::Instant,
};

/// A finished background job, delivered to the UI thread.
pub(crate) enum Message {
    Painted(Arc<RgbaImage>, backend::Result<RgbaImage>),
    Animation(u64, Result<animation::Animation, String>),
    Panorama(backend::Result<RgbaImage>),
    Book(backend::Result<Arc<comic::Book>>),
    Export(backend::Result<()>),
    /// Printing reached its end or its last UI-thread step.
    Printed(backend::Result<platform::PrintProgress>),
    Saved(PathBuf, backend::Result<()>),
    Information(backend::Result<Vec<(String, String)>>),
    Lossless(backend::Result<PathBuf>),
    Restore(backend::Result<(PathBuf, Loaded)>),
    BatchProgress(usize, usize),
    BatchDone(Vec<String>),
    BatchRenamed(PathBuf, PathBuf),
}

impl App {
    /// Applies finished loads and every pending background result.
    pub(super) fn handle_messages(&mut self, ctx: &egui::Context) {
        self.poll_loader(ctx);
        let pending: Vec<Message> = self.background.jobs.drain().collect();
        for m in pending {
            let save_result = match &m {
                Message::Saved(_, result) | Message::Export(result) => Some(result.is_ok()),
                Message::Lossless(result) => Some(result.is_ok()),
                Message::Restore(result) => Some(result.is_ok()),
                Message::BatchDone(errors) => Some(errors.is_empty()),
                _ => None,
            };
            let close_after_save = save_result.is_some_and(|success| self.background.saves.finish(success));
            if !self.background.saves.active() && matches!(self.feedback.dialog, Some(Dialog::Saving { .. }))
            {
                self.feedback.dialog = None;
            }
            self.dispatch(ctx, m);
            if self.background.saves.active() {
                self.background.busy = true;
            }
            if close_after_save {
                self.close_program(ctx);
            }
        }
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        while let Ok(ready) = self.loader.ready.try_recv() {
            if self.document.loading.as_ref().map(|(id, _)| *id) != Some(ready.id) {
                continue;
            }
            self.document.loading = None;
            match ready.result {
                Ok(im) => self.install_prepared(ctx, ready.path, im),
                Err(e) => self.fail(e),
            }
        }
    }

    fn dispatch(&mut self, ctx: &egui::Context, m: Message) {
        match m {
            m @ (Message::Book(_)
            | Message::Animation(..)
            | Message::Information(_)
            | Message::Restore(_)) => self.on_loaded(ctx, m),
            m @ (Message::Painted(..) | Message::Lossless(_) | Message::Panorama(_)) => {
                self.on_edit_result(ctx, m)
            }
            m @ (Message::Saved(..) | Message::Export(_)) => self.on_saved(m),
            m @ (Message::BatchRenamed(..) | Message::BatchProgress(..) | Message::BatchDone(_)) => {
                self.on_batch(m)
            }
            Message::Printed(result) => self.on_printed(result),
        }
    }

    fn on_loaded(&mut self, ctx: &egui::Context, m: Message) {
        match m {
            Message::Animation(generation, result) => {
                if generation == self.animation.generation && self.document.path.is_some() {
                    match result {
                        Ok(animation) if animation.frames.len() > 1 => {
                            self.animation.index = 0;
                            self.animation.loops = 0;
                            self.animation.paused = false;
                            self.animation.deadline = Instant::now() + animation.frames[0].1;
                            self.animation.current = Some(animation);
                        }
                        Ok(_) => {}
                        Err(e) => self.fail(t(&e)),
                    }
                }
            }
            Message::Information(result) => {
                self.background.busy = false;
                match result {
                    Ok(rows) => {
                        self.document.image_info = rows;
                        self.feedback.dialog = Some(Dialog::Information);
                    }
                    Err(e) => self.fail(e),
                }
            }
            Message::Book(r) => {
                self.background.busy = false;
                match r {
                    Ok(b) => {
                        self.document.files = b.pages.clone();
                        self.document.index = 0;
                        self.document.book = Some(b);
                        self.request_load(self.document.files[0].clone());
                    }
                    Err(e) => self.fail(e),
                }
            }
            Message::Restore(r) => {
                self.background.busy = false;
                match r {
                    Ok((p, im)) => {
                        self.install(ctx, p, im);
                        self.toast("Arquivo original restaurado.");
                    }
                    Err(e) => self.fail(e),
                }
            }
            _ => {}
        }
    }

    fn on_edit_result(&mut self, ctx: &egui::Context, m: Message) {
        match m {
            Message::Painted(source, result) => {
                self.background.busy = false;
                if self.document.image.as_ref().is_some_and(|current| Arc::ptr_eq(current, &source)) {
                    match result {
                        Ok(pixels) => self.commit_paint(ctx, pixels),
                        Err(error) => self.fail(t(&error)),
                    }
                }
            }
            Message::Panorama(result) => {
                self.background.busy = false;
                match result {
                    Ok(pixels) => {
                        self.document.path = None;
                        self.document.file_bytes = None;
                        self.document.created = None;
                        self.document.book = None;
                        self.document.files.clear();
                        self.document.jpeg = None;
                        self.document.file_undo = None;
                        self.loader.cancel();
                        self.document.loading = None;
                        self.document.image = Some(Arc::new(pixels));
                        self.edits.history.clear();
                        self.edits.redo.clear();
                        self.edits.selection = None;
                        self.edits.dirty = true;
                        self.view.pan = Vec2::ZERO;
                        self.document.index = 0;
                        self.edits.lossless = false;
                        self.view.align = true;
                        self.view.zoom_notice = None;
                        self.update_texture(ctx);
                    }
                    Err(e) => self.fail(t(&e)),
                }
            }
            Message::Lossless(r) => {
                self.background.busy = false;
                match r {
                    Ok(saved) => {
                        self.edits.selection = None;
                        self.edits.lossless = false;
                        if let Some(source) = self.document.path.clone() {
                            self.document.files = model::folder_files(&source);
                            self.document.index =
                                self.document.files.iter().position(|p| p == &source).unwrap_or(0);
                        }
                        self.toast(format!(
                            "Imagem salva: {}",
                            saved.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                    Err(e) => self.fail(e),
                }
            }
            _ => {}
        }
    }

    fn on_saved(&mut self, m: Message) {
        match m {
            Message::Saved(path, result) => {
                self.background.busy = false;
                match result {
                    Ok(()) => {
                        self.toast("Imagem salva.");
                        self.edits.dirty = false;
                        self.open(path);
                    }
                    Err(e) => self.fail(e),
                }
            }
            Message::Export(r) => {
                self.background.busy = false;
                match r {
                    Ok(()) => self.toast("Imagem exportada."),
                    Err(e) => self.fail(e),
                }
            }
            _ => {}
        }
    }

    fn on_batch(&mut self, m: Message) {
        match m {
            Message::BatchRenamed(old, new) => {
                for path in &mut self.document.files {
                    if *path == old {
                        *path = new.clone();
                    }
                }
                if self.document.path.as_ref() == Some(&old) {
                    self.document.path = Some(new.clone());
                }
                if let Some(undo) = &mut self.document.file_undo {
                    if undo.path == old {
                        undo.path = new;
                    }
                }
                self.loader.invalidate();
            }
            Message::BatchProgress(n, total) => self.background.batch_progress = Some((n, total)),
            Message::BatchDone(errors) => {
                self.background.busy = false;
                self.background.batch_progress = None;
                let cancelled =
                    self.background.batch_cancel.take().map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
                if errors.is_empty() {
                    self.toast(if cancelled {
                        "Lote cancelado. Arquivos concluídos foram mantidos."
                    } else {
                        "Lote concluído."
                    });
                } else {
                    self.fail(format!("Falhas no lote:\n{}", errors.join("\n")));
                }
            }
            _ => {}
        }
    }

    fn on_printed(&mut self, result: backend::Result<platform::PrintProgress>) {
        let result = match result {
            Ok(platform::PrintProgress::Finished { confirm }) => Ok(confirm),
            Ok(platform::PrintProgress::FinishOnUiThread(step)) => step(),
            Err(e) => Err(e),
        };
        match result {
            Ok(true) => self.toast(t("Imagem enviada para a impressora.")),
            Ok(false) => {}
            Err(e) => self.fail(e),
        }
    }
}
