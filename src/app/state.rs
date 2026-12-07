//! Groups of related application state held by [`super::App`].

use super::{dialogs::Dialog, messages::Message, settings::SettingsPage};
use crate::{
    animation, backend, comic, jobs,
    model::{Crop, Fit},
    save_guard, view_rotation,
};
use eframe::egui::{self, Pos2, Rect, Vec2};
use image::RgbaImage;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

/// The open file or comic book and everything derived from it.
#[derive(Default)]
pub(crate) struct Document {
    pub(crate) files: Vec<PathBuf>,
    pub(crate) index: usize,
    pub(crate) path: Option<PathBuf>,
    pub(crate) image: Option<Arc<RgbaImage>>,
    pub(crate) has_alpha: bool,
    pub(crate) file_bytes: Option<u64>,
    pub(crate) created: Option<String>,
    pub(crate) image_info: Vec<(String, String)>,
    pub(crate) texture: Option<egui::TextureHandle>,
    pub(crate) jpeg: Option<backend::JpegInfo>,
    pub(crate) book: Option<Arc<comic::Book>>,
    pub(crate) loading: Option<(u64, Instant)>,
    pub(crate) texture_cache: VecDeque<(u64, egui::TextureHandle)>,
    pub(crate) file_undo: Option<backend::FileUndo>,
    /// The page shown of a multipage document, from 0.
    pub(crate) page: usize,
    /// The page count of the open document; 0 until counted or for single images.
    pub(crate) pages: usize,
}

/// Editing session state: the editor, undo history and the crop selection.
pub(crate) struct Edits {
    pub(crate) editor: crate::editor::Editor,
    pub(crate) dirty: bool,
    pub(crate) history: Vec<(Arc<RgbaImage>, bool)>,
    pub(crate) redo: Vec<(Arc<RgbaImage>, bool)>,
    pub(crate) selection: Option<Crop>,
    pub(crate) lossless: bool,
    pub(crate) ratio: Option<f32>,
    pub(crate) drag_start: Option<(Pos2, Crop, u8)>,
    /// Every effect with the settings last applied from the Effects dialog.
    pub(crate) effects: Vec<crate::effects::Effect>,
    /// The selection to restore once the effect running inside it has finished.
    pub(crate) reselect: Option<Crop>,
    /// Effects and fills act outside the selection instead of inside it.
    pub(crate) inverted: bool,
    /// The most recent selection, for Restore last selection.
    pub(crate) last_selection: Option<Crop>,
    /// Every geometry operation with the settings last applied.
    pub(crate) geometry: Vec<crate::app::dialogs::GeometryOperation>,
    /// Straighten mode: the next drag on the image draws the line to level.
    pub(crate) straighten: bool,
    /// Where the straighten line starts, while it is being drawn.
    pub(crate) straighten_from: Option<Pos2>,
    /// The freehand outline and the selection rectangle it belongs to; it applies while the
    /// selection is that rectangle.
    pub(crate) outline: Option<(Crop, crate::selection::Outline)>,
    /// The freehand outline being drawn, in view pixels.
    pub(crate) lasso: Vec<[f32; 2]>,
}

/// How the image is positioned and scaled on the canvas.
pub(crate) struct ViewState {
    pub(crate) fit: Fit,
    pub(crate) wheel_fit: Fit,
    pub(crate) zoom: f32,
    pub(crate) rotation: view_rotation::Rotation,
    pub(crate) align: bool,
    pub(crate) pan: Vec2,
    pub(crate) canvas: Rect,
    pub(crate) shown: Rect,
    pub(crate) pixel_ratio: f32,
    pub(crate) zoom_notice: Option<(String, Instant)>,
}

/// Full-screen and menu chrome visibility.
pub(crate) struct Chrome {
    pub(crate) fullscreen: bool,
    pub(crate) last_shown: Option<Instant>,
    pub(crate) opacity: f32,
    pub(crate) rect: Rect,
    pub(crate) hide_cursor: bool,
    pub(crate) menu_bottom: f32,
    /// The window title last sent; every viewport command makes egui paint another frame.
    pub(crate) title: String,
    /// The Histogram window is open.
    pub(crate) histogram: bool,
    pub(crate) histogram_cache: Option<super::ui::histogram::HistogramCache>,
    /// The EXIF window, while open.
    pub(crate) exif: Option<super::ui::exif_window::ExifView>,
}

/// Slideshow timing and pause state.
pub(crate) struct Slideshow {
    pub(crate) active: bool,
    pub(crate) paused: bool,
    pub(crate) last_advance: Instant,
    pub(crate) pause_down: bool,
    /// When the current slide appeared, while its transition plays.
    pub(crate) faded_at: Option<Instant>,
    /// The transition of the current slide.
    pub(crate) transition: crate::slideshow::Transition,
    /// The time and text that images of the slideshow list set for themselves.
    pub(crate) notes: std::collections::HashMap<std::path::PathBuf, crate::slideshow::SlideNote>,
    /// The music player, while the slideshow plays music.
    pub(crate) music: Option<std::process::Child>,
}

/// Playback state of an animated image.
pub(crate) struct AnimationState {
    pub(crate) current: Option<animation::Animation>,
    pub(crate) generation: u64,
    pub(crate) index: usize,
    pub(crate) loops: u32,
    pub(crate) deadline: Instant,
    pub(crate) paused: bool,
    /// Texture and translucency of each frame, uploaded the first time the frame is shown.
    pub(crate) textures: Vec<Option<(egui::TextureHandle, bool)>>,
}

impl AnimationState {
    /// Stops the animation and releases its frame textures.
    pub(crate) fn stop(&mut self) {
        self.current = None;
        self.textures.clear();
    }
}

/// Dialogs and messages shown to the user.
pub(crate) struct Feedback {
    pub(crate) dialog: Option<Dialog>,
    pub(crate) settings_page: SettingsPage,
    /// The text of the error dialog, already translated.
    pub(crate) error: Option<String>,
    pub(crate) notice: Option<(String, Instant)>,
}

/// Background work and the flags that depend on it.
pub(crate) struct Background {
    pub(crate) jobs: jobs::Jobs<Message>,
    pub(crate) busy: bool,
    pub(crate) saves: save_guard::SaveGuard,
    pub(crate) batch_progress: Option<(usize, usize)>,
    pub(crate) batch_cancel: Option<Arc<AtomicBool>>,
    /// Set while the running batch is paused.
    pub(crate) batch_pause: Option<Arc<AtomicBool>>,
    /// The existing file a running batch asks about, and where the answer goes.
    pub(crate) batch_question: Option<(std::path::PathBuf, std::sync::mpsc::Sender<crate::batch::Answer>)>,
    pub(crate) force_close: bool,
    /// Set to stop watching the folder for new images.
    pub(crate) watch: Option<Arc<AtomicBool>>,
}
