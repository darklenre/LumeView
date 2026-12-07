//! Watching the folder for new images, extracting animation frames, and sizing the window to
//! the image.

use crate::{
    app::{messages::Message, App},
    error::{Error, Result},
    model, platform, publish,
};
use eframe::egui;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

/// How often the watched folder is listed.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

/// The supported images inside `folder`, and in its subfolders with `recursive`.
fn images_in(folder: &Path, recursive: bool) -> HashSet<PathBuf> {
    crate::batch::images_in(folder, recursive).into_iter().filter(|path| path.is_file()).collect()
}

impl App {
    /// Starts or stops watching the open image's folder.
    pub(crate) fn toggle_watch(&mut self) {
        if let Some(stop) = self.background.watch.take() {
            stop.store(true, Ordering::Relaxed);
            self.toast("Stopped watching the folder.");
            return;
        }
        let Some(folder) = self.document.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf) else {
            self.toast("Open an image first: its folder is watched.");
            return;
        };
        self.watch(folder);
    }
    /// Watches a folder the user picks, instead of a folder being watched.
    pub(crate) fn watch_chosen_folder(&mut self) {
        if let Some(folder) = platform::file_dialog().pick_folder() {
            if let Some(stop) = self.background.watch.take() {
                stop.store(true, Ordering::Relaxed);
            }
            self.watch(folder);
        }
    }
    /// Watches `folder` (with its subfolders when set): each new image that appears is shown, or
    /// only added to the list, as soon as its size stops changing.
    fn watch(&mut self, folder: PathBuf) {
        let recursive = self.settings.watch_subfolders;
        let stop = Arc::new(AtomicBool::new(false));
        self.background.watch = Some(stop.clone());
        let reporter = self.background.jobs.sender();
        self.toast("Watching the folder for new images.");
        self.background.jobs.spawn(move || {
            let mut known = images_in(&folder, recursive);
            // A new file is shown once two listings in a row saw the same size.
            let mut growing: Vec<(PathBuf, u64)> = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(WATCH_INTERVAL);
                let now = images_in(&folder, recursive);
                for path in now.difference(&known) {
                    if !growing.iter().any(|(p, _)| p == path) {
                        growing.push((path.clone(), u64::MAX));
                    }
                }
                growing.retain_mut(|(path, size)| {
                    let current = std::fs::metadata(&*path).map(|m| m.len()).unwrap_or(0);
                    if current > 0 && current == *size {
                        reporter.send(Message::Watched(path.clone()));
                        false
                    } else {
                        *size = current;
                        now.contains(path)
                    }
                });
                known = now.into_iter().filter(|p| !growing.iter().any(|(g, _)| g == p)).collect();
            }
            Message::WatchEnded
        });
    }
    /// Shows a new image of the watched folder unless the current one has unsaved changes or a
    /// dialog is open; with the list-only setting, adds it to the list of images instead.
    pub(crate) fn on_watched(&mut self, path: PathBuf) {
        if self.settings.watch_list_only {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if self.document.book.is_none() && !self.document.files.contains(&path) {
                self.document.files.push(path);
            }
            self.toast(format!("{}: {name}", crate::i18n::t("New image")));
            return;
        }
        if !self.edits.dirty && self.feedback.dialog.is_none() && !self.background.busy {
            self.open(path);
        }
    }
    /// Writes every frame of the animation as a numbered PNG to a folder the user picks.
    pub(crate) fn extract_frames(&mut self) {
        let Some(frames) = self.animation.current.as_ref().map(|a| a.frames.clone()) else {
            return;
        };
        if self.background.busy {
            return;
        }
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
            .map_or_else(|| "frame".to_owned(), |s| s.to_string_lossy().into_owned());
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || {
            let digits = frames.len().to_string().len().max(3);
            let result: Result<()> = frames.iter().enumerate().try_for_each(|(index, (pixels, _))| {
                let dest = folder.join(format!("{stem}_frame{:0digits$}.png", index + 1));
                let staged = publish::stage_in(&folder, ".png")?;
                pixels
                    .write_to(&mut std::io::BufWriter::new(staged.as_file()), image::ImageFormat::Png)
                    .map_err(|e| Error::Detailed { message: "Extract all frames", detail: e.to_string() })?;
                publish::publish(staged, &dest, publish::Collision::Refuse)
            });
            Message::Export(result)
        });
    }
    /// Lists the folder again in the order of `settings.sort`, keeping the current image.
    pub(crate) fn resort_folder(&mut self) {
        if self.document.book.is_some() {
            return;
        }
        if let Some(path) = self.document.path.clone() {
            self.document.files = model::folder_files(&path, self.settings.sort);
            self.document.index = self.document.files.iter().position(|p| *p == path).unwrap_or(0);
        }
    }
    /// Keeps only the folder's images whose names match the wildcard `pattern`.
    pub(crate) fn filter_folder(&mut self, pattern: &str) {
        let matching: Vec<PathBuf> = self
            .document
            .files
            .iter()
            .filter(|p| {
                crate::app::dialogs::wildcard(pattern, &p.file_name().unwrap_or_default().to_string_lossy())
            })
            .cloned()
            .collect();
        if matching.is_empty() {
            self.toast("No image matches the filter.");
            return;
        }
        let current = self.document.path.clone();
        self.document.files = matching;
        match current.and_then(|c| self.document.files.iter().position(|p| *p == c)) {
            Some(index) => self.document.index = index,
            None => {
                self.document.index = 0;
                self.request_load(self.document.files[0].clone());
            }
        }
        self.toast(format!(
            "{}: {}",
            crate::i18n::t("Images matching the filter"),
            self.document.files.len()
        ));
    }
    /// Starts the slideshow over `files`, or over the current folder without them, with the time
    /// and text that `notes` set for some images, and the music when one is chosen.
    pub(crate) fn start_slideshow(
        &mut self,
        files: Option<Vec<PathBuf>>,
        notes: std::collections::HashMap<PathBuf, crate::slideshow::SlideNote>,
    ) {
        if let Some(files) = files.filter(|f| !f.is_empty()) {
            if self.confirm_abandon(crate::app::dialogs::PendingAction::Navigate(0)) {
                return;
            }
            self.document.book = None;
            self.document.files = files;
            self.document.index = 0;
            self.request_load(self.document.files[0].clone());
        }
        self.slideshow.notes = notes;
        self.slideshow.active = true;
        self.slideshow.paused = false;
        self.slideshow.last_advance = std::time::Instant::now();
        self.stop_music();
        if let Some(music) = self.settings.slide_music.clone() {
            let mut player = crate::backend::command("ffplay");
            player
                .args(["-nodisp", "-autoexit", "-loop", "0", "-loglevel", "quiet"])
                .arg(&music)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            platform::end_with_parent(&mut player);
            let player = player.spawn();
            match player {
                Ok(child) => self.slideshow.music = Some(child),
                Err(_) => self.toast("Music needs ffplay, which comes with ffmpeg."),
            }
        }
    }
    /// Starts the slideshow over the current folder, or stops it.
    pub(crate) fn toggle_slideshow(&mut self) {
        if self.slideshow.active {
            self.slideshow.active = false;
        } else {
            self.start_slideshow(None, Default::default());
        }
    }
    /// Stops the slideshow music.
    pub(crate) fn stop_music(&mut self) {
        if let Some(mut player) = self.slideshow.music.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
    }
    /// Runs `work`, which writes files, in the background and reports it like an export.
    pub(crate) fn run_export(&mut self, work: impl FnOnce() -> crate::error::Result<()> + Send + 'static) {
        if self.background.busy {
            return;
        }
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || Message::Export(work()));
    }
    /// Resizes the window so that the image fits at its original size, within the screen.
    pub(crate) fn fit_window_to_image(&mut self, ctx: &egui::Context) {
        if self.document.image.is_none() || self.chrome.fullscreen {
            return;
        }
        let (w, h) = self.view_dimensions();
        let ppp = ctx.pixels_per_point();
        let chrome = ctx.screen_rect().size() - self.view.canvas.size();
        let mut size = egui::vec2(w as f32 / ppp, h as f32 / ppp) + chrome;
        if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
            size = size.min(monitor * 0.95);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
    }
}
