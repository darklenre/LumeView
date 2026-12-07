//! JPEG file operations run in the background: lossless transforms, comments, IPTC and EXIF
//! dates, on the open file or on every JPEG of its folder.

use crate::{
    app::{messages::Message, App},
    error::{Error, Result},
    exif_edit, jpeg_meta, lossless,
};
use std::path::{Path, PathBuf};

/// Whether `path` names a JPEG file.
pub(crate) fn is_jpeg(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "jfif"))
}

impl App {
    /// The open JPEG file, or every JPEG of its folder with `folder`.
    pub(crate) fn jpeg_targets(&self, folder: bool) -> Vec<PathBuf> {
        if folder && self.document.book.is_none() {
            self.document.files.iter().filter(|p| is_jpeg(p)).cloned().collect()
        } else {
            self.document.path.iter().filter(|p| is_jpeg(p)).cloned().collect()
        }
    }
    /// Runs `edit` on each file in the background and reports the files written.
    pub(crate) fn run_jpeg_job(
        &mut self,
        files: Vec<PathBuf>,
        edit: impl Fn(&Path) -> Result<PathBuf> + Send + 'static,
    ) {
        if files.is_empty() || self.background.busy {
            return;
        }
        self.background.busy = true;
        self.background.saves.begin();
        self.background.jobs.spawn(move || {
            let mut written = Vec::new();
            let mut failures = Vec::new();
            for file in &files {
                match edit(file) {
                    Ok(path) => written.push(path),
                    Err(error) => failures.push(format!("{}: {}", file.display(), error.user_message())),
                }
            }
            let result = if failures.is_empty() {
                Ok(written)
            } else {
                Err(Error::Detailed {
                    message: "Some files could not be changed.",
                    detail: failures.join("\n"),
                })
            };
            Message::JpegWritten(result)
        });
    }
    /// Reloads the open file when it was rewritten and lists the folder again for new copies.
    pub(crate) fn on_jpeg_written(&mut self, result: Result<Vec<PathBuf>>) {
        self.background.busy = false;
        match result {
            Ok(written) => {
                let current = self.document.path.clone();
                if let Some(current) = current {
                    self.resort_folder();
                    if written.contains(&current) {
                        self.edits.dirty = false;
                        self.open(current);
                    }
                }
                self.toast(format!("{}: {}", crate::i18n::t("Files written"), written.len()));
            }
            Err(error) => {
                self.resort_folder();
                self.fail(error);
            }
        }
    }
    pub(crate) fn lossless_operations(&mut self, op: lossless::Lossless, overwrite: bool, folder: bool) {
        let files = self.jpeg_targets(folder);
        self.run_jpeg_job(files, move |path| lossless::apply(path, &op, overwrite));
    }
    /// Writes the comment and the IPTC fields of the open JPEG.
    /// Writes the comment and IPTC fields to the open JPEG. With `folder`, writes them to every
    /// JPEG of the folder instead, but only the fields that are filled in: the others, and an
    /// empty comment, leave each file's own values.
    pub(crate) fn write_jpeg_text(&mut self, comment: String, iptc: Vec<(u8, String)>, folder: bool) {
        let files = self.jpeg_targets(folder);
        self.run_jpeg_job(files, move |path| {
            let bytes = std::fs::read(path)?;
            let bytes =
                if folder && comment.is_empty() { bytes } else { jpeg_meta::set_comment(&bytes, &comment)? };
            let fields = if folder {
                let filled: Vec<(u8, String)> = iptc.iter().filter(|(_, v)| !v.is_empty()).cloned().collect();
                jpeg_meta::merge_iptc(&jpeg_meta::iptc(&bytes), &filled)
            } else {
                iptc.clone()
            };
            let bytes = jpeg_meta::set_iptc(&bytes, &fields)?;
            lossless::replace(path, &bytes)?;
            Ok(path.to_owned())
        });
    }
    /// Changes the EXIF date of the open JPEG or of every JPEG in its folder. With `step`, each
    /// following file of a Set gets that much later; with `file_date`, the file's modification
    /// time follows the new date.
    pub(crate) fn change_exif_dates(
        &mut self,
        change: exif_edit::DateChange,
        folder: bool,
        step: chrono::Duration,
        file_date: bool,
    ) {
        let files = self.jpeg_targets(folder);
        let order = std::sync::Mutex::new(0i32);
        self.run_jpeg_job(files, move |path| {
            let index = {
                let mut n = order.lock().unwrap_or_else(|e| e.into_inner());
                *n += 1;
                *n - 1
            };
            let change = match change {
                exif_edit::DateChange::Set(date) => exif_edit::DateChange::Set(date + step * index),
                shift => shift,
            };
            let bytes = std::fs::read(path)?;
            let (bytes, taken) = exif_edit::change_dates(&bytes, change)?;
            lossless::replace(path, &bytes)?;
            if file_date {
                let local = taken
                    .and_local_timezone(chrono::Local)
                    .earliest()
                    .ok_or(Error::Message("Invalid date."))?;
                std::fs::File::options().write(true).open(path)?.set_modified(local.into())?;
            }
            Ok(path.to_owned())
        });
    }
}
