#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ai_webp;
mod animation;
mod backend;
mod batch;
mod comic;
mod dialog_art;
mod editor;
mod effects;
mod error;
mod generation;
mod heal_preview;
mod i18n;
mod icons;
mod image_details;
mod information_panel;
mod jxl_metadata;
mod keymap;
mod loader;
mod model;
mod paint;
mod panorama;
mod parent_window;
mod preferences;
#[cfg(not(windows))]
mod print;
mod publish;
mod remove;
mod save_dialog;
mod save_guard;
mod save_metadata;
mod text_layer;
mod tiles;
mod ui_fonts;
mod view_rotation;
use i18n::{t, Language};

use backend::{Format, Loaded};
use eframe::egui::{self, Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use image::RgbaImage;
use model::{Crop, Fit};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

const RATIOS: [(&str, Option<f32>); 7] = [
    ("Livre", None),
    ("1:1", Some(1.0)),
    ("16:9", Some(16.0 / 9.0)),
    ("9:16", Some(9.0 / 16.0)),
    ("10:16", Some(10.0 / 16.0)),
    ("8:16", Some(8.0 / 16.0)),
    ("Original", Some(-1.0)),
];
const FITS: [(&str, Fit); 7] = [
    ("1  Tamanho original (1:1)", Fit::Original),
    ("2  Ajustar apenas imagens grandes", Fit::Large),
    ("3  Ajustar todas à janela", Fit::All),
    ("4  Esticar à janela", Fit::Stretch),
    ("5  Ajustar largura", Fit::Width),
    ("6  Ajustar altura", Fit::Height),
    ("7  Ajustar lado menor", Fit::SmallSide),
];
const TOOLBAR_BUTTON_SIZE: f32 = 30.0;
const REQUIRED_TOOLBAR_BUTTONS: usize = 4;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
enum Theme {
    #[default]
    Dark,
    Light,
    #[serde(alias = "Blue")]
    Neon,
    System,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct ToolbarButtons {
    open: bool,
    save: bool,
    previous: bool,
    next: bool,
    zoom_out: bool,
    zoom_in: bool,
    recycle: bool,
    information: bool,
}

impl Default for ToolbarButtons {
    fn default() -> Self {
        Self {
            open: true,
            save: false,
            previous: false,
            next: false,
            zoom_out: true,
            zoom_in: true,
            recycle: true,
            information: true,
        }
    }
}

impl ToolbarButtons {
    fn width(&self) -> f32 {
        let optional_count = [
            self.open,
            self.save,
            self.previous,
            self.next,
            self.zoom_out,
            self.zoom_in,
            self.recycle,
            self.information,
        ]
        .into_iter()
        .filter(|&visible| visible)
        .count();
        (REQUIRED_TOOLBAR_BUTTONS + optional_count) as f32 * TOOLBAR_BUTTON_SIZE
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SettingsPage {
    Appearance,
    Toolbar,
    Viewing,
    Fullscreen,
    Export,
    Language,
    Shortcuts,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    fit: Fit,
    theme: Theme,
    language: Language,
    title_color: [u8; 3],
    screen_color: [u8; 3],
    checkerboard: bool,
    title_size: f32,
    title_position: u8,
    title_alignment: u8,
    show_art_title: bool,
    title_background_transparency: u8,
    jpeg_quality: u8,
    webp_quality: u8,
    jxl_quality: u8,
    save_quality: u8,
    save_format: Option<Format>,
    ratio: usize,
    slide_seconds: f32,
    show_toolbar: bool,
    toolbar_buttons: ToolbarButtons,
    show_status_bar: bool,
    show_title_bar: bool,
    auto_restart: bool,
    zoom_top_left: bool,
    menu_transparency: u8,
    manual_ratio: [f32; 2],
    neon_color: [u8; 3],
    shortcuts: std::collections::BTreeMap<String, String>,
}
impl Settings {
    fn export_quality(&self, format: Format) -> u8 {
        match format {
            Format::Jpeg => self.jpeg_quality,
            Format::Webp => self.webp_quality,
            Format::Jxl => self.jxl_quality,
            Format::Png => 100,
        }
    }

    fn remember_save(&mut self, format: Format, quality: Option<u8>) {
        self.save_format = Some(format);
        if let Some(quality) = quality {
            self.save_quality = quality;
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fit: Fit::Large,
            theme: Theme::Dark,
            language: Language::English,
            title_color: [0, 255, 0],
            screen_color: [0, 0, 0],
            checkerboard: true,
            title_size: 14.0,
            title_position: 0,
            title_alignment: 0,
            show_art_title: true,
            title_background_transparency: 75,
            jpeg_quality: 80,
            webp_quality: 80,
            jxl_quality: backend::DEFAULT_JXL_QUALITY,
            save_quality: save_dialog::DEFAULT_QUALITY,
            save_format: None,
            ratio: 3,
            slide_seconds: 4.0,
            show_toolbar: true,
            toolbar_buttons: ToolbarButtons::default(),
            show_status_bar: false,
            show_title_bar: true,
            auto_restart: true,
            zoom_top_left: false,
            menu_transparency: 0,
            manual_ratio: [2.0, 1.0],
            neon_color: [0, 255, 200],
            shortcuts: Default::default(),
        }
    }
}

enum PendingAction {
    Open(PathBuf),
    Load(PathBuf),
    Navigate(isize),
    Paste,
    Panorama,
    Delete(bool),
    Close,
}

enum Dialog {
    Saving {
        close_selected: bool,
    },
    Effect(effects::Adjustment),
    GoTo(String, bool),
    Panorama {
        files: Vec<panorama::Input>,
        vertical: bool,
        gap: String,
        color: [u8; 3],
    },
    ManualRatio {
        width: String,
        height: String,
        lossless: bool,
    },
    Unsaved {
        action: Option<PendingAction>,
        cancel_selected: bool,
    },
    FolderEnd {
        selected: usize,
    },
    Rename(String, String, bool),
    Resize(String, String, bool),
    Delete {
        permanent: bool,
        cancel_selected: bool,
    },
    Help,
    About,
    Information,
    SaveOriginal(PathBuf),
    SaveAs {
        format: Format,
        quality: u8,
        preserve_metadata: bool,
    },
    Dependencies,
    Settings,
    Search(String),
    Batch {
        files: Vec<PathBuf>,
        dest: PathBuf,
        format: Format,
        quality: u8,
        resize: bool,
        width: String,
        height: String,
        proportional: bool,
        percentage: bool,
        percent: String,
        rename: bool,
        name: String,
        digits: String,
        start: String,
        convert: bool,
        preserve_ai: bool,
    },
}
enum Message {
    Painted(Arc<RgbaImage>, backend::Result<RgbaImage>),
    Animation(u64, Result<animation::Animation, String>),
    Panorama(backend::Result<RgbaImage>),
    Book(backend::Result<Arc<comic::Book>>),
    Export(backend::Result<()>),
    #[cfg_attr(not(windows), allow(dead_code))] // Windows shell printing only.
    Print(backend::Result<tempfile::TempPath>),
    /// Linux portal printing finished: Ok(false) when the dialog was cancelled.
    #[cfg_attr(windows, allow(dead_code))]
    Printed(backend::Result<bool>),
    Saved(PathBuf, backend::Result<()>),
    Information(backend::Result<Vec<(String, String)>>),
    Lossless(backend::Result<PathBuf>),
    Restore(backend::Result<(PathBuf, Loaded)>),
    BatchProgress(usize, usize),
    BatchDone(Vec<String>),
    BatchRenamed(PathBuf, PathBuf),
}

struct App {
    editor: editor::Editor,
    animation: Option<animation::Animation>,
    animation_generation: u64,
    animation_index: usize,
    animation_loops: u32,
    animation_deadline: Instant,
    animation_paused: bool,
    print_snapshots: Vec<tempfile::TempPath>,
    /// False on Wayland, where winit delivers no dropped files.
    file_drop: bool,
    pixel_ratio: f32,
    tiles: tiles::Renderer,
    settings: Settings,
    book: Option<Arc<comic::Book>>,
    logo: egui::TextureHandle,
    dialog_art: dialog_art::Cache,
    checker_texture: egui::TextureHandle,
    files: Vec<PathBuf>,
    index: usize,
    path: Option<PathBuf>,
    image: Option<Arc<RgbaImage>>,
    has_alpha: bool,
    file_bytes: Option<u64>,
    created: Option<String>,
    image_info: Vec<(String, String)>,
    texture: Option<egui::TextureHandle>,
    jpeg: Option<backend::JpegInfo>,
    dirty: bool,
    history: Vec<(Arc<RgbaImage>, bool)>,
    redo: Vec<(Arc<RgbaImage>, bool)>,
    file_undo: Option<backend::FileUndo>,
    selection: Option<Crop>,
    lossless: bool,
    ratio: Option<f32>,
    drag_start: Option<(Pos2, Crop, u8)>,
    fit: Fit,
    wheel_fit: Fit,
    zoom: f32,
    view_rotation: view_rotation::Rotation,
    align_view: bool,
    pan: Vec2,
    canvas: Rect,
    shown: Rect,
    fullscreen: bool,
    fullscreen_chrome_last: Option<Instant>,
    fullscreen_chrome_opacity: f32,
    chrome_rect: Rect,
    hide_cursor: bool,
    #[cfg_attr(not(windows), allow(dead_code))] // Pause key is read through Win32 only.
    pause_down: bool,
    dialog: Option<Dialog>,
    settings_page: SettingsPage,
    error: Option<String>,
    busy: bool,
    saves: save_guard::SaveGuard,
    force_close: bool,
    loader: loader::Loader,
    loading: Option<(u64, Instant)>,
    texture_cache: VecDeque<(u64, egui::TextureHandle)>,
    menu_bottom: f32,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
    slide: bool,
    paused: bool,
    last_slide: Instant,
    last_navigation: Instant,
    notice: Option<(String, Instant)>,
    zoom_notice: Option<(String, Instant)>,
    batch_progress: Option<(usize, usize)>,
    batch_cancel: Option<Arc<AtomicBool>>,
    clipboard: Option<arboard::Clipboard>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut settings: Settings = cc
            .storage
            .and_then(|s| s.get_string("settings"))
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| Settings { language: i18n::system_language(), ..Settings::default() });
        i18n::set_language(settings.language);
        keymap::migrate_jpeg_shortcut(&mut settings.shortcuts);
        keymap::preserve_existing_x_shortcut(&mut settings.shortcuts);
        if let Some(binding) = settings.shortcuts.remove("Ctrl+Shift+S") {
            if binding != "Ctrl+Shift+S" {
                settings.shortcuts.entry("W".into()).or_insert(binding);
            }
        }
        ui_fonts::install(&cc.egui_ctx);
        parent_window::remember(cc);
        cc.egui_ctx.set_theme(match settings.theme {
            Theme::Dark | Theme::Neon => egui::ThemePreference::Dark,
            Theme::Light => egui::ThemePreference::Light,
            Theme::System => egui::ThemePreference::System,
        });
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            editor: editor::Editor::new(),
            animation: None,
            animation_generation: 0,
            animation_index: 0,
            animation_loops: 0,
            animation_deadline: Instant::now(),
            animation_paused: false,
            print_snapshots: Vec::new(),
            file_drop: supports_file_drop(cc),
            pixel_ratio: cc.egui_ctx.pixels_per_point(),
            tiles: tiles::Renderer::default(),
            fit: settings.fit,
            wheel_fit: settings.fit,
            settings,
            book: None,
            checker_texture: cc.egui_ctx.load_texture(
                "transparency-checker",
                egui::ColorImage {
                    size: [2, 2],
                    pixels: vec![
                        Color32::from_gray(170),
                        Color32::from_gray(220),
                        Color32::from_gray(220),
                        Color32::from_gray(170),
                    ],
                },
                egui::TextureOptions::NEAREST_REPEAT,
            ),
            dialog_art: dialog_art::Cache::default(),
            logo: cc.egui_ctx.load_texture(
                "lumeview-cat",
                egui::ColorImage::from_rgba_unmultiplied([128, 128], &cat_icon().rgba),
                egui::TextureOptions::LINEAR,
            ),
            files: vec![],
            index: 0,
            path: None,
            image: None,
            has_alpha: false,
            file_bytes: None,
            created: None,
            image_info: vec![],
            texture: None,
            jpeg: None,
            dirty: false,
            history: vec![],
            redo: vec![],
            file_undo: None,
            selection: None,
            lossless: false,
            ratio: None,
            drag_start: None,
            zoom: 1.0,
            view_rotation: view_rotation::Rotation::default(),
            align_view: false,
            pan: Vec2::ZERO,
            canvas: Rect::NOTHING,
            shown: Rect::NOTHING,
            fullscreen: cc.egui_ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
            hide_cursor: false,
            fullscreen_chrome_last: None,
            fullscreen_chrome_opacity: 0.0,
            chrome_rect: Rect::NOTHING,
            pause_down: false,
            dialog: None,
            settings_page: SettingsPage::Appearance,
            error: None,
            busy: false,
            saves: save_guard::SaveGuard::default(),
            force_close: false,
            loader: loader::Loader::new(cc.egui_ctx.clone()),
            loading: None,
            texture_cache: VecDeque::new(),
            menu_bottom: 25.0,
            tx,
            rx,
            slide: false,
            paused: false,
            last_slide: Instant::now(),
            last_navigation: Instant::now(),
            notice: None,
            zoom_notice: None,
            batch_progress: None,
            batch_cancel: None,
            clipboard: None,
        };
        cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(app.settings.show_title_bar));
        if let Some(p) = std::env::args_os().nth(1) {
            app.open(PathBuf::from(p));
        }
        app
    }
    fn source_path(&self) -> Option<PathBuf> {
        self.book.as_ref().map(|b| b.source.clone()).or_else(|| self.path.clone())
    }
    fn display_name(&self) -> String {
        if let Some(b) = &self.book {
            return format!(
                "{} — {}",
                b.source.file_name().unwrap_or_default().to_string_lossy(),
                b.names.get(self.index).cloned().unwrap_or_default()
            );
        }
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("Novo documento"))
    }
    fn toast(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }
    fn fail(&mut self, s: impl Into<String>) {
        self.error = Some(s.into());
    }
    fn confirm_abandon(&mut self, action: PendingAction) -> bool {
        if !self.dirty {
            return false;
        }
        self.slide = false;
        self.dialog = Some(Dialog::Unsaved { action: Some(action), cancel_selected: true });
        true
    }
    fn close_program(&mut self, ctx: &egui::Context) {
        if self.force_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.saves.active() {
            if !matches!(self.dialog, Some(Dialog::Saving { .. })) {
                self.dialog = Some(Dialog::Saving { close_selected: false });
            }
            return;
        }
        if !self.confirm_abandon(PendingAction::Close) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn menu_visuals(&self, ui: &mut egui::Ui) {
        let alpha = ((100 - self.settings.menu_transparency.min(100)) as f32 * 2.55).round() as u8;
        let visuals = ui.visuals_mut();
        let c = visuals.panel_fill;
        visuals.panel_fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
        let c = visuals.window_fill;
        visuals.window_fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
    }
    fn open(&mut self, p: PathBuf) {
        if self.confirm_abandon(PendingAction::Open(p.clone())) {
            return;
        }
        if !p.is_file() {
            self.fail("Arquivo não encontrado.");
            return;
        }
        let p = std::path::absolute(&p).unwrap_or(p);
        self.loader.invalidate();
        self.texture_cache.clear();
        if comic::supported(&p) {
            self.loading = None;
            self.busy = true;
            let tx = self.tx.clone();
            let ctx = self.loader.context();
            std::thread::spawn(move || {
                let _ = tx.send(Message::Book(comic::Book::open(p)));
                ctx.request_repaint();
            });
            return;
        }
        self.book = None;
        self.files = model::folder_files(&p);
        self.index = self.files.iter().position(|x| x == &p).unwrap_or(0);
        self.request_load(p);
    }
    fn request_load(&mut self, p: PathBuf) {
        if self.book.is_none() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico")) && p.is_file()
        {
            self.open(p);
            return;
        }
        if self.confirm_abandon(PendingAction::Load(p.clone())) {
            if let Some(path) = &self.path {
                self.index = self.files.iter().position(|f| f == path).unwrap_or(self.index);
            }
            return;
        }
        if self.busy {
            return;
        }
        self.animation = None;
        self.animation_generation = self.animation_generation.wrapping_add(1);
        self.fit = self.wheel_fit;
        self.zoom = 1.0;
        // Keep the currently displayed page in place while the next one loads.
        // install_prepared resets the new page and aligns width-fit at the top
        // before its first canvas paint.
        if self.fit != Fit::Width {
            self.pan = Vec2::ZERO;
        }
        self.zoom_notice = None;
        self.last_navigation = Instant::now();
        self.tiles.clear();
        self.selection = None;
        self.lossless = false;
        let (id, cached) = self.loader.request(p.clone());
        if let Some(im) = cached {
            let ctx = self.loader.context();
            self.install_prepared(&ctx, p, im);
        } else {
            self.loading = Some((id, Instant::now()));
        }
    }
    fn install(&mut self, ctx: &egui::Context, p: PathBuf, loaded: Loaded) {
        self.loader.invalidate();
        self.texture_cache.clear();
        let im = self.loader.prepare(loaded);
        self.install_prepared(ctx, p, im);
    }
    fn install_prepared(&mut self, ctx: &egui::Context, p: PathBuf, im: Arc<loader::Prepared>) {
        self.animation = None;
        self.animation_generation = self.animation_generation.wrapping_add(1);
        if self.book.is_none() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) {
            let (tx, ctx, path, generation) =
                (self.tx.clone(), ctx.clone(), p.clone(), self.animation_generation);
            std::thread::spawn(move || {
                let _ = tx.send(Message::Animation(generation, animation::load(&path)));
                ctx.request_repaint();
            });
        }
        self.loading = None;
        self.tiles.clear();
        self.path = if self.book.is_none() { Some(p) } else { None };
        self.jpeg = if self.book.is_none() { im.loaded.jpeg } else { None };
        self.has_alpha = im.has_alpha;
        self.file_bytes = im.file_bytes;
        self.created = im.created.map(|time| {
            chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M:%S").to_string()
        });
        self.image = Some(im.loaded.pixels.clone());
        self.dirty = false;
        self.history.clear();
        self.redo.clear();
        self.selection = None;
        self.pan = Vec2::ZERO;
        self.align_view = true;

        if let Some((_, texture)) = self.texture_cache.iter().find(|(serial, _)| *serial == im.serial) {
            self.texture = Some(texture.clone());
        } else {
            let texture = ctx.load_texture(
                "image",
                egui::ImageData::Color(im.display.clone()),
                egui::TextureOptions::LINEAR,
            );
            self.texture_cache.push_back((im.serial, texture.clone()));
            self.texture = Some(texture);
            while self.texture_cache.len() > 3 {
                self.texture_cache.pop_front();
            }
        }
        let len = self.files.len();
        if len > 1 {
            let mut paths = vec![
                self.files[(self.index + 1) % len].clone(),
                self.files[(self.index + len - 1) % len].clone(),
            ];
            if len > 2 {
                paths.push(self.files[(self.index + 2) % len].clone());
            }
            self.loader.prefetch(paths);
        }
    }
    fn update_texture(&mut self, ctx: &egui::Context) {
        self.tiles.clear();
        if let Some(im) = &self.image {
            self.has_alpha = im.pixels().any(|p| p[3] < 255);
            let limit = ctx.input(|i| i.max_texture_side) as u32;
            let small = if im.width() > limit || im.height() > limit {
                Some(image::imageops::thumbnail(&**im, limit, limit))
            } else {
                None
            };
            let display = small.as_ref().unwrap_or(im);
            let ci = egui::ColorImage::from_rgba_unmultiplied(
                [display.width() as usize, display.height() as usize],
                display.as_raw(),
            );
            // Never mutate a texture retained for the original cached image.
            self.texture = Some(ctx.load_texture("edited", ci, egui::TextureOptions::LINEAR));
        }
    }
    fn messages(&mut self, ctx: &egui::Context) {
        while let Ok(ready) = self.loader.ready.try_recv() {
            if self.loading.as_ref().map(|(id, _)| *id) != Some(ready.id) {
                continue;
            }
            self.loading = None;
            match ready.result {
                Ok(im) => self.install_prepared(ctx, ready.path, im),
                Err(e) => self.fail(e),
            }
        }
        while let Ok(m) = self.rx.try_recv() {
            let save_result = match &m {
                Message::Saved(_, result) | Message::Export(result) => Some(result.is_ok()),
                Message::Lossless(result) => Some(result.is_ok()),
                Message::Restore(result) => Some(result.is_ok()),
                Message::BatchDone(errors) => Some(errors.is_empty()),
                _ => None,
            };
            let close_after_save = save_result.is_some_and(|success| self.saves.finish(success));
            if !self.saves.active() && matches!(self.dialog, Some(Dialog::Saving { .. })) {
                self.dialog = None;
            }
            match m {
                Message::BatchRenamed(old, new) => {
                    for path in &mut self.files {
                        if *path == old {
                            *path = new.clone();
                        }
                    }
                    if self.path.as_ref() == Some(&old) {
                        self.path = Some(new.clone());
                    }
                    if let Some(undo) = &mut self.file_undo {
                        if undo.path == old {
                            undo.path = new;
                        }
                    }
                    self.loader.invalidate();
                }
                Message::Animation(generation, result) => {
                    if generation == self.animation_generation && self.path.is_some() {
                        match result {
                            Ok(animation) if animation.frames.len() > 1 => {
                                self.animation_index = 0;
                                self.animation_loops = 0;
                                self.animation_paused = false;
                                self.animation_deadline = Instant::now() + animation.frames[0].1;
                                self.animation = Some(animation);
                            }
                            Ok(_) => {}
                            Err(e) => self.fail(t(&e)),
                        }
                    }
                }
                Message::Saved(path, result) => {
                    self.busy = false;
                    match result {
                        Ok(()) => {
                            self.toast("Imagem salva.");
                            self.dirty = false;
                            self.open(path);
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Message::Information(result) => {
                    self.busy = false;
                    match result {
                        Ok(rows) => {
                            self.image_info = rows;
                            self.dialog = Some(Dialog::Information);
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Message::Painted(source, result) => {
                    self.busy = false;
                    if self.image.as_ref().is_some_and(|current| Arc::ptr_eq(current, &source)) {
                        match result {
                            Ok(pixels) => self.commit_paint(ctx, pixels),
                            Err(error) => self.fail(t(&error)),
                        }
                    }
                }
                Message::Panorama(result) => {
                    self.busy = false;
                    match result {
                        Ok(pixels) => {
                            self.path = None;
                            self.file_bytes = None;
                            self.created = None;
                            self.book = None;
                            self.files.clear();
                            self.jpeg = None;
                            self.file_undo = None;
                            self.loader.cancel();
                            self.loading = None;
                            self.image = Some(Arc::new(pixels));
                            self.history.clear();
                            self.redo.clear();
                            self.selection = None;
                            self.dirty = true;
                            self.pan = Vec2::ZERO;
                            self.index = 0;
                            self.lossless = false;
                            self.align_view = true;
                            self.zoom_notice = None;
                            self.update_texture(ctx);
                        }
                        Err(e) => self.fail(t(&e)),
                    }
                }
                Message::Book(r) => {
                    self.busy = false;
                    match r {
                        Ok(b) => {
                            self.files = b.pages.clone();
                            self.index = 0;
                            self.book = Some(b);
                            self.request_load(self.files[0].clone());
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Message::Print(result) => match result {
                    Ok(snapshot) => {
                        if let Err(e) = backend::open_print_dialog(&snapshot) {
                            self.fail(e);
                        }
                        self.print_snapshots.push(snapshot);
                    }
                    Err(e) => self.fail(e),
                },
                Message::Printed(result) => match result {
                    Ok(true) => self.toast(t("Imagem enviada para a impressora.")),
                    Ok(false) => {}
                    Err(e) => self.fail(e),
                },
                Message::Export(r) => {
                    self.busy = false;
                    match r {
                        Ok(()) => self.toast("Imagem exportada."),
                        Err(e) => self.fail(e),
                    }
                }
                Message::Lossless(r) => {
                    self.busy = false;
                    match r {
                        Ok(saved) => {
                            self.selection = None;
                            self.lossless = false;
                            if let Some(source) = self.path.clone() {
                                self.files = model::folder_files(&source);
                                self.index = self.files.iter().position(|p| p == &source).unwrap_or(0);
                            }
                            self.toast(format!(
                                "Imagem salva: {}",
                                saved.file_name().unwrap_or_default().to_string_lossy()
                            ));
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Message::Restore(r) => {
                    self.busy = false;
                    match r {
                        Ok((p, im)) => {
                            self.install(ctx, p, im);
                            self.toast("Arquivo original restaurado.");
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Message::BatchProgress(n, total) => self.batch_progress = Some((n, total)),
                Message::BatchDone(errors) => {
                    self.busy = false;
                    self.batch_progress = None;
                    let cancelled =
                        self.batch_cancel.take().map(|c| c.load(Ordering::Relaxed)).unwrap_or(false);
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
            }
            if self.saves.active() {
                self.busy = true;
            }
            if close_after_save {
                self.close_program(ctx);
            }
        }
    }
    fn navigate(&mut self, delta: isize) {
        if self.dialog.is_none() && self.confirm_abandon(PendingAction::Navigate(delta)) {
            return;
        }
        if self.dialog.is_some() {
            return;
        }
        if self.files.is_empty() {
            return;
        }
        if self.book.is_none()
            && !self.settings.auto_restart
            && model::at_folder_end(self.index, delta, self.files.len())
        {
            self.dialog = Some(Dialog::FolderEnd { selected: 0 });
            return;
        }
        self.index = model::next_index(self.index, delta, self.files.len());
        self.request_load(self.files[self.index].clone());
        self.last_slide = Instant::now();
    }
    fn print_image(&mut self, ctx: &egui::Context) {
        let Some(pixels) = self.image.clone() else {
            return;
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        #[cfg(not(windows))]
        {
            let title = self
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "LumeView".into());
            match print::prepare(&title) {
                Ok(Some(prepared)) => {
                    std::thread::spawn(move || {
                        let _ = tx.send(Message::Printed(print::print(&pixels, &title, prepared)));
                        ctx.request_repaint();
                    });
                }
                Ok(None) => {}
                Err(e) => self.fail(e),
            }
        }
        #[cfg(windows)]
        std::thread::spawn(move || {
            let result = backend::print_image(&pixels);
            let _ = tx.send(Message::Print(result));
            ctx.request_repaint();
        });
    }
    fn choose_open(&mut self) {
        if let Some(p) = parent_window::file_dialog()
            .add_filter(
                t("Imagens"),
                &[
                    "jpg", "jpeg", "png", "webp", "jxl", "avif", "gif", "bmp", "tif", "tiff", "heic", "ico",
                    "svg", "svgz", "cbz",
                ],
            )
            .add_filter(t("Formatos adicionais (ImageMagick)"), model::EXTRA_EXTENSIONS)
            .pick_file()
        {
            self.open(p);
        }
    }
    fn panorama_dialog(&mut self) {
        if self.confirm_abandon(PendingAction::Panorama) {
            return;
        }
        self.dialog =
            Some(Dialog::Panorama { files: Vec::new(), vertical: false, gap: "0".into(), color: [0, 0, 0] });
    }
    fn dimensions(&self) -> (u32, u32) {
        self.image.as_ref().map(|i| i.dimensions()).unwrap_or((1, 1))
    }
    fn view_dimensions(&self) -> (u32, u32) {
        self.view_rotation.dimensions(self.dimensions())
    }
    fn rotate_view(&mut self, clockwise: Option<bool>) {
        if let Some(clockwise) = clockwise {
            self.view_rotation.turn(clockwise);
        } else {
            self.view_rotation = view_rotation::Rotation::default();
        }
        self.pan = Vec2::ZERO;
        self.align_view = true;
        self.drag_start = None;
    }
    fn view_rotation_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(t("Girar exibição"), |ui| {
            if item(ui, "Girar exibição 90° à direita", "R") {
                self.rotate_view(Some(true));
            }
            if item(ui, "Girar exibição 90° à esquerda", "L") {
                self.rotate_view(Some(false));
            }
            ui.add_enabled_ui(!self.view_rotation.is_default(), |ui| {
                if item(ui, "Restaurar orientação da exibição", "") {
                    self.rotate_view(None);
                }
            });
        });
    }
    fn rotate_lossless(&mut self, degrees: u16) {
        if self.busy || self.loading.is_some() || self.dirty || self.jpeg.is_none() {
            return;
        }
        let Some(path) = self.path.clone() else {
            return;
        };
        self.busy = true;
        self.saves.begin();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Message::Lossless(backend::save_lossless_rotation(&path, degrees)));
        });
    }
    fn crop_choices(&mut self, ui: &mut egui::Ui, lossless: bool) {
        for (n, (label, ratio)) in RATIOS.iter().enumerate() {
            if item(ui, label, "") {
                self.settings.ratio = n;
                self.begin_crop(*ratio, lossless);
            }
        }
        ui.separator();
        if item(ui, "Proporção manual", "") {
            self.dialog = Some(Dialog::ManualRatio {
                width: self.settings.manual_ratio[0].to_string(),
                height: self.settings.manual_ratio[1].to_string(),
                lossless,
            });
        }
    }
    fn invert_crop_ratio(&mut self) {
        if self.image.is_none() || self.busy || self.fullscreen {
            return;
        }
        let Some(crop) = self.selection else {
            return;
        };
        self.drag_start = None;
        if let Some(ratio) = self.ratio {
            self.begin_crop(Some(ratio.recip()), self.lossless);
        } else {
            let (width, height) = self.dimensions();
            self.selection = Some(crop.invert_ratio(width, height));
            self.align_selection();
        }
    }
    fn begin_crop(&mut self, ratio: Option<f32>, lossless: bool) {
        if self.image.is_none() || self.busy || self.fullscreen {
            return;
        }
        if lossless {
            if self.dirty {
                self.fail("O recorte JPEG sem perdas exige a imagem original, sem edições em memória. Recarregue com F5.");
                return;
            }
            match self.jpeg {
                None => {
                    self.fail("O recorte sem perdas está disponível apenas para arquivos JPEG.");
                    return;
                }
                Some(j) if j.orientation != 1 => {
                    self.fail("Esta versão exige JPEG com orientação EXIF normal (1) para crop sem perdas. Use o recorte comum.");
                    return;
                }
                _ => {}
            }
        }
        let (w, h) = self.dimensions();
        self.ratio = ratio.map(|r| if r < 0.0 { w as f32 / h as f32 } else { r });
        self.lossless = lossless;
        self.selection = Some(Crop::centered(w, h, self.ratio));
        self.align_selection();
        self.toast(if lossless {
            "Recorte JPEG sem perdas: Enter ou Ctrl+Y salva uma cópia na mesma pasta; Esc cancela."
        } else {
            "Recorte: Enter ou Ctrl+Y aplica em memória; Esc cancela."
        });
    }
    fn align_selection(&mut self) {
        let (w, h) = self.dimensions();
        if let Some(c) = self.selection {
            self.selection = Some(if self.lossless {
                self.jpeg.map(|j| c.aligned(w, h, j.mcu)).unwrap_or(c.bounded(w, h))
            } else {
                c.bounded(w, h)
            });
        }
    }
    fn select_entire_image(&mut self) {
        let (w, h) = self.dimensions();
        let entire = Crop { x: 0, y: 0, w, h };
        self.selection = if self.selection == Some(entire) { None } else { Some(entire) };
    }
    fn apply_effect(&mut self, ctx: &egui::Context, effect: effects::Effect) {
        if self.busy {
            return;
        }
        let Some(source) = self.image.clone() else {
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let pixels = effects::apply(&source, effect);
            let _ = tx.send(Message::Painted(source, Ok(pixels)));
            context.request_repaint();
        });
    }
    fn edit(&mut self, ctx: &egui::Context, f: impl FnOnce(&RgbaImage) -> RgbaImage) {
        self.animation = None;
        self.animation_generation = self.animation_generation.wrapping_add(1);
        if self.busy {
            return;
        }
        if let Some(im) = self.image.take() {
            let new = f(&im);
            self.history.push((im, self.dirty));
            while self.history.len() > 1
                && (self.history.len() > 8
                    || self.history.iter().map(|(im, _)| im.as_raw().len()).sum::<usize>()
                        > 256 * 1024 * 1024)
            {
                self.history.remove(0);
            }
            self.redo.clear();
            self.image = Some(Arc::new(new));
            self.dirty = true;
            self.selection = None;
            self.pan = Vec2::ZERO;
            self.update_texture(ctx);
        }
    }
    fn commit_paint(&mut self, ctx: &egui::Context, pixels: RgbaImage) {
        if let Some(old) = self.image.replace(Arc::new(pixels)) {
            self.history.push((old, self.dirty));
            while self.history.len() > 1
                && (self.history.len() > 8
                    || self.history.iter().map(|(im, _)| im.as_raw().len()).sum::<usize>()
                        > 256 * 1024 * 1024)
            {
                self.history.remove(0);
            }
        }
        self.redo.clear();
        self.dirty = true;
        self.selection = None;
        self.animation = None;
        self.animation_generation = self.animation_generation.wrapping_add(1);
        self.update_texture(ctx);
    }
    fn apply_crop(&mut self, ctx: &egui::Context) {
        if self.fullscreen {
            return;
        }
        let Some(c) = self.selection else {
            return;
        };
        if self.busy {
            return;
        }
        if self.lossless {
            let Some(p) = self.path.clone() else {
                return;
            };
            self.busy = true;
            self.saves.begin();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let r = backend::save_lossless_crop(&p, c);
                let _ = tx.send(Message::Lossless(r));
            });
        } else {
            self.edit(ctx, |im| image::imageops::crop_imm(im, c.x, c.y, c.w, c.h).to_image());
        }
    }
    fn undo(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        if let Some((im, dirty)) = self.history.pop() {
            if let Some(current) = self.image.replace(im) {
                self.redo.push((current, self.dirty));
            }
            self.dirty = dirty;
            self.selection = None;
            self.update_texture(ctx);
        } else if self.file_undo.as_ref().map(|u| Some(&u.path) == self.path.as_ref()).unwrap_or(false) {
            let undo = self.file_undo.take().unwrap();
            self.busy = true;
            self.saves.begin();
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let r = undo.restore().and_then(|p| backend::load(&p).map(|im| (p, im)));
                let _ = tx.send(Message::Restore(r));
            });
        }
    }
    fn redo(&mut self, ctx: &egui::Context) {
        if let Some((im, dirty)) = self.redo.pop() {
            if let Some(current) = self.image.replace(im) {
                self.history.push((current, self.dirty));
            }
            self.dirty = dirty;
            self.selection = None;
            self.update_texture(ctx);
        }
    }
    fn show_information(&mut self) {
        let Some(pixels) = self.image.clone() else {
            return;
        };
        let path =
            self.path.clone().or_else(|| self.book.as_ref().and_then(|b| b.pages.get(self.index).cloned()));
        let tx = self.tx.clone();
        let ctx = self.loader.context();
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Message::Information(image_details::information(path.as_deref(), &pixels)));
            ctx.request_repaint();
        });
    }
    fn export_ai_webp(&mut self) {
        if self.busy {
            return;
        }
        let Some(pixels) = self.image.clone() else {
            return;
        };
        let Some(prompt) = ai_webp::prompt(&self.image_info) else {
            return;
        };
        let source = self.source_path();
        let stem = source.as_deref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy();
        let mut dialog = parent_window::file_dialog()
            .set_title(t("Salvar WebP com parâmetros de IA (80%)"))
            .set_file_name(format!("{stem}-ai.webp"))
            .add_filter("WebP", &["webp"]);
        if let Some(parent) = source.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(parent);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let tx = self.tx.clone();
        let context = self.loader.context();
        self.busy = true;
        self.saves.begin();
        std::thread::spawn(move || {
            let result = ai_webp::export(&pixels, &path, &prompt, Format::Webp, 80, true);
            let _ = tx.send(Message::Export(result));
            context.request_repaint();
        });
    }
    fn save_original(&mut self) {
        if self.image.is_none() || self.busy {
            return;
        }
        let format = match self
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("jpg" | "jpeg") => Format::Jpeg,
            Some("webp") => Format::Webp,
            Some("jxl") => Format::Jxl,
            _ => Format::Png,
        };
        let format = self.settings.save_format.unwrap_or(format);
        let source = self
            .path
            .clone()
            .or_else(|| self.book.as_ref().and_then(|book| book.pages.get(self.index).cloned()));
        let last_quality = if save_dialog::QUALITY_PRESETS.contains(&self.settings.save_quality) {
            self.settings.save_quality
        } else {
            save_dialog::DEFAULT_QUALITY
        };
        if cfg!(windows) {
            match save_dialog::choose(source.as_deref(), format, last_quality) {
                Ok(Some(choice)) => {
                    self.settings.remember_save(choice.format, choice.quality);
                    let quality = if choice.format == Format::Png {
                        100
                    } else {
                        choice.quality.unwrap_or(last_quality)
                    };
                    let pixels = self.image.clone().unwrap();
                    let tx = self.tx.clone();
                    let context = self.loader.context();
                    self.busy = true;
                    self.saves.begin();
                    std::thread::spawn(move || {
                        let result = match source.as_deref().filter(|_| choice.preserve_metadata) {
                            Some(source) => {
                                save_metadata::save(&pixels, source, &choice.path, choice.format, quality)
                            }
                            None => backend::export(&pixels, &choice.path, choice.format, quality),
                        };
                        let _ = tx.send(Message::Saved(choice.path, result));
                        context.request_repaint();
                    });
                }
                Ok(None) => {}
                Err(error) => self.fail(error),
            }
            return;
        }
        self.dialog = Some(Dialog::SaveAs { format, quality: last_quality, preserve_metadata: false });
    }

    fn export_dialog(&mut self, format: Format) {
        self.export_dialog_with_metadata(format, false, None);
    }

    fn export_dialog_with_metadata(
        &mut self,
        format: Format,
        preserve_metadata: bool,
        quality: Option<u8>,
    ) -> bool {
        if self.image.is_none() || self.busy {
            return false;
        }
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).unwrap_or_default().to_string_lossy();
        let mut d = parent_window::file_dialog()
            .set_file_name(format!("{stem}-export.{}", format.ext()))
            .add_filter(format.coder(), &[format.ext()]);
        if let Some(p) = &self.path {
            if let Some(parent) = p.parent() {
                d = d.set_directory(parent);
            }
        }
        let Some(p) = d.save_file() else {
            return false;
        };
        // The native dialog already confirms replacement of this exact path.
        self.export_to(p, format, preserve_metadata, quality);
        true
    }
    fn export_to(&mut self, p: PathBuf, format: Format, preserve_metadata: bool, quality: Option<u8>) {
        let Some(im) = self.image.clone() else {
            return;
        };
        self.busy = true;
        self.saves.begin();
        let tx = self.tx.clone();
        let q = quality.unwrap_or_else(|| self.settings.export_quality(format));
        let source = preserve_metadata
            .then(|| {
                self.path
                    .clone()
                    .or_else(|| self.book.as_ref().and_then(|book| book.pages.get(self.index).cloned()))
            })
            .flatten();
        let context = self.loader.context();
        std::thread::spawn(move || {
            let result = match source.as_deref() {
                Some(source) => save_metadata::save(&im, source, &p, format, q),
                None => backend::export(&im, &p, format, q),
            };
            let _ = tx.send(Message::Export(result));
            context.request_repaint();
        });
    }
    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        if self.fullscreen {
            self.selection = None;
            self.drag_start = None;
            self.lossless = false;
        }
        if self.fit == Fit::Width || self.settings.zoom_top_left {
            self.align_view = true;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        if !self.fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.settings.show_title_bar));
        }
    }
    fn zoom_by(&mut self, f: f32) {
        let (w, h) = self.view_dimensions();
        let s = model::display_scale(
            self.fit,
            (w, h),
            (self.canvas.width(), self.canvas.height()),
            self.zoom,
            self.pixel_ratio,
        )
        .0;
        self.zoom = (s * self.pixel_ratio * f).clamp(0.01, 64.0);
        if self.fit != Fit::Custom {
            self.wheel_fit = self.fit;
        }
        self.fit = Fit::Custom;
        if self.settings.zoom_top_left {
            self.align_view = true;
        }
        self.show_zoom_notice();
    }
    fn zoom_at_pointer(&mut self, factor: f32, pointer: Pos2) {
        let old = self.shown;
        if old.width() <= 0.0 || old.height() <= 0.0 {
            return;
        }
        self.zoom_by(factor);
        let (w, h) = self.view_dimensions();
        let (sx, sy) = model::display_scale(
            self.fit,
            (w, h),
            (self.canvas.width(), self.canvas.height()),
            self.zoom,
            self.pixel_ratio,
        );
        let (x, y) = model::anchored_zoom_pan(
            (pointer.x, pointer.y),
            (old.left(), old.top()),
            (old.width(), old.height()),
            (w as f32 * sx, h as f32 * sy),
            (self.canvas.center().x, self.canvas.center().y),
            (self.canvas.width(), self.canvas.height()),
        );
        self.pan = Vec2::new(x, y);
        self.align_view = false;
    }
    fn toggle_zoom_alignment(&mut self) {
        self.settings.zoom_top_left = !self.settings.zoom_top_left;
        self.pan = Vec2::ZERO;
        self.align_view = true;
        let label =
            if self.settings.zoom_top_left { "Zoom: canto superior esquerdo" } else { "Zoom: centro" };
        self.zoom_notice = Some((t(label), Instant::now()));
    }
    fn set_fit(&mut self, fit: Fit) {
        self.fit = fit;
        if fit != Fit::Custom {
            self.wheel_fit = fit;
        }
        self.pan = Vec2::ZERO;
        self.align_view = true;
        self.show_zoom_notice();
    }
    fn show_zoom_notice(&mut self) {
        let label = FITS
            .iter()
            .find(|(_, fit)| *fit == self.fit)
            .map(|(label, _)| label.to_string())
            .unwrap_or_else(|| format!("Zoom manual · {:.0}%", self.zoom * 100.0));
        self.zoom_notice = Some((label, Instant::now()));
    }
    fn rename(&mut self, name: &str) {
        if let Err(e) = model::validate_filename(name) {
            self.fail(e);
            return;
        }
        let Some(p) = self.path.clone() else {
            return;
        };
        let dest = p.with_file_name(name);
        if dest == p {
            return;
        }
        if dest.exists() {
            self.fail("Já existe um arquivo com esse nome. Nenhum arquivo foi substituído.");
            return;
        }
        match std::fs::rename(&p, &dest) {
            Ok(()) => {
                if let Some(u) = &mut self.file_undo {
                    if u.path == p {
                        u.path = dest.clone();
                    }
                }
                self.files = model::folder_files(&dest);
                self.index = self.files.iter().position(|f| f == &dest).unwrap_or(0);
                self.path = Some(dest);
                self.toast("Arquivo renomeado. O conteúdo e o formato não foram convertidos.");
            }
            Err(e) => self.fail(e.to_string()),
        }
    }
    fn clipboard_copy(&mut self) {
        if let Some(im) = &self.image {
            let selected =
                self.selection.map(|c| image::imageops::crop_imm(&**im, c.x, c.y, c.w, c.h).to_image());
            let im = selected.as_ref().unwrap_or(im);
            let r = (|| {
                if self.clipboard.is_none() {
                    self.clipboard = Some(arboard::Clipboard::new()?);
                }
                self.clipboard.as_mut().unwrap().set_image(arboard::ImageData {
                    width: im.width() as usize,
                    height: im.height() as usize,
                    bytes: std::borrow::Cow::Borrowed(im.as_raw()),
                })
            })();
            match r {
                Ok(()) => self.toast("Imagem copiada."),
                Err(e) => self.fail(e.to_string()),
            }
        }
    }
    fn clipboard_paste(&mut self, ctx: &egui::Context) {
        if self.confirm_abandon(PendingAction::Paste) {
            return;
        }
        match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            Ok(im) => {
                if let Some(pixels) =
                    RgbaImage::from_raw(im.width as u32, im.height as u32, im.bytes.into_owned())
                {
                    self.path = None;
                    self.file_bytes = None;
                    self.created = None;
                    self.book = None;
                    self.files.clear();
                    self.jpeg = None;
                    self.file_undo = None;
                    self.loader.cancel();
                    self.loading = None;
                    self.image = Some(Arc::new(pixels));
                    self.history.clear();
                    self.redo.clear();
                    self.selection = None;
                    self.dirty = true;
                    self.pan = Vec2::ZERO;
                    self.index = 0;
                    self.lossless = false;
                    self.align_view = true;
                    self.zoom_notice = None;
                    self.update_texture(ctx);
                }
            }
            Err(arboard::Error::ContentNotAvailable) => {
                self.fail(t("Não há uma imagem na área de transferência."));
            }
            Err(_) => self.fail(t("Não foi possível acessar a área de transferência.")),
        }
    }
    fn move_file(&mut self, copy: bool) {
        let Some(p) = self.path.clone() else {
            return;
        };
        if let Some(dir) = parent_window::file_dialog()
            .set_title(if copy { "Copiar para pasta" } else { "Mover para pasta" })
            .pick_folder()
        {
            let dest = dir.join(p.file_name().unwrap_or_default());
            if dest.exists() {
                self.fail("O destino já existe. Nenhum arquivo foi substituído.");
                return;
            }
            let result = (|| -> std::io::Result<()> {
                // create_new prevents clobbering a destination created after the check.
                let mut input = std::fs::File::open(&p)?;
                let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(&dest)?;
                std::io::copy(&mut input, &mut output)?;
                output.sync_all()?;
                if !copy {
                    std::fs::remove_file(&p)?;
                }
                Ok(())
            })();
            match result {
                Ok(()) => {
                    if !copy {
                        if let Some(u) = &mut self.file_undo {
                            if u.path == p {
                                u.path = dest.clone();
                            }
                        }
                        self.open(dest);
                    }
                    self.toast(if copy { "Arquivo copiado." } else { "Arquivo movido." });
                }
                Err(e) => self.fail(e.to_string()),
            }
        }
    }
    fn confirm_delete(&mut self, permanent: bool) {
        if self.path.is_some() {
            self.dialog = Some(Dialog::Delete { permanent, cancel_selected: false });
        }
    }
    fn delete(&mut self, permanent: bool) {
        if self.confirm_abandon(PendingAction::Delete(permanent)) {
            return;
        }
        let Some(p) = self.path.clone() else {
            return;
        };
        let result = if permanent {
            std::fs::remove_file(&p).map_err(|e| e.to_string())
        } else {
            trash::delete(&p).map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => {
                self.files.retain(|f| f != &p);
                self.image = None;
                self.texture = None;
                self.path = None;
                self.file_bytes = None;
                self.created = None;
                self.file_undo = None;
                if !self.files.is_empty() {
                    self.index = self.index.min(self.files.len() - 1);
                    self.request_load(self.files[self.index].clone());
                }
            }
            Err(e) => self.fail(e),
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn start_batch(
        &mut self,
        files: Vec<PathBuf>,
        dest: PathBuf,
        format: Format,
        quality: u8,
        resize: Option<batch::Resize>,
        naming: Option<batch::Naming>,
        convert: bool,
        preserve_ai: bool,
    ) {
        if files.is_empty() {
            return;
        }
        self.busy = true;
        self.saves.begin();
        self.batch_progress = Some((0, files.len()));
        let tx = self.tx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch_cancel = Some(cancel.clone());
        std::thread::spawn(move || {
            let mut errors = vec![];
            let total = files.len();
            for (n, p) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let r = (|| {
                    if !convert && resize.is_none() {
                        let naming = naming.as_ref().ok_or("Nome ou numeração inválidos.")?;
                        let extension = p.extension().unwrap_or_default().to_string_lossy();
                        let name = naming.filename(n, &extension)?;
                        let new = batch::rename_file(p, &name)?;
                        let _ = tx.send(Message::BatchRenamed(p.clone(), new));
                        return Ok(());
                    }
                    let source_extension = p.extension().unwrap_or_default().to_string_lossy();
                    let extension = if convert { format.ext() } else { source_extension.as_ref() };
                    let filename = if let Some(naming) = &naming {
                        naming.filename(n, extension)?
                    } else {
                        format!("{}.{}", p.file_stem().unwrap_or_default().to_string_lossy(), extension)
                    };
                    let mut target = dest.join(&filename);
                    let mut count = 1;
                    while target.exists() {
                        if naming.is_some() {
                            return Err("O destino já existe. Nenhum arquivo foi substituído.".into());
                        }
                        let stem = Path::new(&filename).file_stem().unwrap_or_default().to_string_lossy();
                        target = dest.join(format!("{stem}-{count}.{extension}"));
                        count += 1;
                    }
                    let im = backend::load(p)?;
                    let resized = resize.map(|r| batch::resized(&im.pixels, r)).transpose()?;
                    if convert {
                        batch::export_converted(
                            resized.as_ref().unwrap_or(&im.pixels),
                            p,
                            &target,
                            format,
                            quality,
                            preserve_ai,
                        )
                    } else {
                        batch::export_resized_original(
                            resized.as_ref().unwrap_or(&im.pixels),
                            p,
                            &target,
                            quality,
                        )
                    }
                })();
                if let Err(e) = r {
                    errors.push(format!("{}: {e}", p.display()));
                }
                let _ = tx.send(Message::BatchProgress(n + 1, total));
            }
            let _ = tx.send(Message::BatchDone(errors));
        });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        // egui-winit consumes the press of Ctrl+V for text paste, even if
        // the clipboard only holds an image. Its release still carries modifiers.
        let paste = events.iter().any(|e| match e {
            egui::Event::Paste(_) => true,
            egui::Event::Key { key: Key::V, pressed: false, modifiers, .. } => {
                modifiers.command || modifiers.ctrl
            }
            _ => false,
        });
        if paste && self.dialog.is_none() && self.error.is_none() && !self.busy && !ctx.wants_keyboard_input()
        {
            self.clipboard_paste(ctx);
        }
        for e in events {
            if self.dialog.is_none() && self.error.is_none() && !self.busy && !ctx.wants_keyboard_input() {
                match &e {
                    egui::Event::Copy => {
                        self.clipboard_copy();
                        continue;
                    }
                    egui::Event::Cut
                        if ctx.input(|i| {
                            model::shift_delete_cut(
                                i.modifiers.shift,
                                i.modifiers.ctrl || i.modifiers.command,
                                i.modifiers.alt,
                            )
                        }) =>
                    {
                        if self.loading.is_none() {
                            self.confirm_delete(true);
                        }
                        continue;
                    }
                    egui::Event::Paste(_) => continue,
                    _ => {}
                }
            }
            let egui::Event::Key { key, pressed: true, modifiers: m, repeat, .. } = e else {
                continue;
            };
            if self.error.is_some() {
                if key == Key::Escape || key == Key::Enter {
                    self.error = None;
                }
                continue;
            }
            if self.dialog.is_some() {
                if key == Key::Escape {
                    if matches!(self.dialog, Some(Dialog::Saving { .. })) {
                        self.saves.cancel_wait();
                    }
                    self.dialog = None;
                }
                continue;
            }
            if key == Key::F12 && !m.ctrl && !m.alt && !m.shift && !repeat {
                if !self.busy && self.editor.start.is_none() {
                    self.editor.enabled = !self.editor.enabled;
                }
                continue;
            }
            if ctx.wants_keyboard_input() {
                continue;
            }
            if self.editor.enabled && !self.fullscreen {
                if let Some(tool) = self.editor.shortcut_tool(key, m) {
                    if !repeat
                        && !self.busy
                        && self.loading.is_none()
                        && self.editor.start.is_none()
                        && !self.editor.pending()
                    {
                        self.editor.select_tool(tool);
                    }
                    continue;
                }
            }
            let Some((key, m)) = keymap::remap(key, m, &self.settings.shortcuts) else {
                continue;
            };
            // Any key resumes a paused slideshow, except the pause key itself (handled below).
            if self.slide && self.paused && key != Key::F9 {
                self.paused = false;
                self.last_slide = Instant::now();
            }
            if key == Key::Escape {
                if let Some(cancel) = &self.batch_cancel {
                    cancel.store(true, Ordering::Relaxed);
                    self.toast("Cancelando após a imagem atual");
                    continue;
                }
                if self.selection.take().is_some() {
                    self.lossless = false;
                } else if self.fullscreen {
                    self.toggle_fullscreen(ctx);
                    self.slide = false;
                } else {
                    self.close_program(ctx);
                }
                continue;
            }
            if key == Key::Enter {
                if self.selection.is_some() {
                    if !repeat && !self.busy && self.loading.is_none() {
                        self.apply_crop(ctx);
                    }
                } else if !repeat {
                    self.toggle_fullscreen(ctx);
                }
                continue;
            }
            if key == Key::F && !m.ctrl && !m.alt && !m.command {
                self.toggle_fullscreen(ctx);
                continue;
            }
            if key == Key::T && !m.ctrl && !m.alt && !m.command {
                if self.fullscreen && !repeat {
                    self.settings.show_art_title = !self.settings.show_art_title;
                }
                continue;
            }
            if self.busy {
                continue;
            }
            // Keep navigation responsive, but never edit the previously displayed file
            // while a different file is being decoded.
            if self.loading.is_some()
                && !matches!(
                    key,
                    Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::ArrowUp
                        | Key::ArrowDown
                        | Key::Space
                        | Key::Backspace
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Home
                        | Key::End
                        | Key::Num0
                        | Key::Num1
                        | Key::Num2
                        | Key::Num3
                        | Key::Num4
                        | Key::Num5
                        | Key::Num6
                        | Key::Num7
                        | Key::Num8
                        | Key::Num9
                        | Key::F5
                        | Key::O
                        | Key::F1
                )
            {
                continue;
            }
            if m.ctrl || m.command {
                if let Some(n) = key_number(key) {
                    let amount = if n == 0 { 10 } else { n };
                    self.navigate(if m.shift { -(amount as isize) } else { amount as isize });
                    continue;
                }
                match key {
                    Key::O => self.choose_open(),
                    Key::P => self.print_image(ctx),
                    Key::A => self.select_entire_image(),
                    Key::C | Key::Insert => self.clipboard_copy(),
                    Key::V => self.clipboard_paste(ctx),
                    Key::Y => self.apply_crop(ctx),
                    Key::Z => self.undo(ctx),
                    Key::J => self.redo(ctx),

                    Key::H => {
                        self.set_fit(Fit::Original);
                    }
                    Key::G => self.apply_effect(ctx, effects::Effect::Grayscale),
                    Key::R => {
                        let (w, h) = self.dimensions();
                        self.dialog = Some(Dialog::Resize(w.to_string(), h.to_string(), true));
                    }
                    Key::S => {
                        if m.shift {
                            self.export_dialog(Format::Webp)
                        } else {
                            self.save_original()
                        }
                    }
                    Key::L if m.shift => {
                        self.begin_crop(RATIOS[self.settings.ratio.min(RATIOS.len() - 1)].1, true)
                    }
                    Key::N => {
                        if let Some(p) = &self.path {
                            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
                            c.arg(p);
                            if let Err(e) = c.spawn() {
                                self.fail(e.to_string());
                            }
                        }
                    }
                    Key::M => {
                        if !self.files.is_empty() {
                            let n = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .subsec_nanos() as usize
                                % self.files.len();
                            self.navigate(n as isize - self.index as isize);
                        }
                    }
                    Key::F => self.dialog = Some(Dialog::Search(String::new())),
                    Key::W => {
                        self.slide = !self.slide;
                        self.paused = false;
                        self.last_slide = Instant::now();
                    }
                    Key::Home => self.navigate(-(self.index as isize)),
                    Key::End => self.navigate(self.files.len() as isize - 1 - self.index as isize),
                    Key::PageUp => self.navigate(-1),
                    Key::PageDown => self.navigate(1),
                    Key::Space if self.selection.is_none() => self.navigate(5),
                    Key::Backspace if self.selection.is_none() => self.navigate(-5),
                    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => self.arrow(key, m),
                    _ => {}
                }
            } else {
                match key {
                    Key::F1 => self.dialog = Some(Dialog::Help),
                    Key::F2 | Key::F6 => {
                        if let Some(p) = &self.path {
                            self.dialog = Some(Dialog::Rename(
                                p.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                                p.extension().unwrap_or_default().to_string_lossy().into_owned(),
                                true,
                            ));
                        }
                    }
                    Key::F5 => {
                        if let Some(p) = self.source_path() {
                            self.open(p);
                        }
                    }
                    Key::F7 => self.move_file(false),
                    Key::F8 => self.move_file(true),
                    Key::F11 => self.hide_cursor = !self.hide_cursor,
                    // F9 pauses on every platform; the Pause key also works on Windows.
                    Key::F9 if !repeat && self.slide => {
                        self.paused = !self.paused;
                        self.last_slide = Instant::now();
                    }
                    Key::P => self.dialog = Some(Dialog::Settings),
                    Key::C if !m.alt && !m.shift && !repeat => self.toggle_zoom_alignment(),
                    Key::R if !m.alt && !m.shift && !repeat && self.image.is_some() => {
                        self.rotate_view(Some(true))
                    }
                    Key::L if !m.alt && !m.shift && !repeat && self.image.is_some() => {
                        self.rotate_view(Some(false))
                    }
                    Key::I => self.show_information(),
                    Key::E => self.export_dialog(Format::Jpeg),
                    Key::W => self.export_dialog(Format::Webp),
                    Key::Q => self.export_dialog(Format::Png),
                    Key::X if !m.alt && !m.shift && !repeat => self.export_dialog(Format::Jxl),
                    Key::Delete => self.confirm_delete(m.shift),
                    Key::Plus | Key::Equals => self.zoom_by(1.25),
                    Key::Minus => self.zoom_by(0.8),
                    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => self.arrow(key, m),
                    Key::Space => self.navigate(1),
                    Key::Backspace => self.navigate(-1),
                    Key::PageDown => self.page_scroll(1, m, repeat),
                    Key::PageUp => self.page_scroll(-1, m, repeat),
                    Key::Home => {
                        if self.fit == Fit::Custom || self.fit == Fit::Original {
                            self.pan.x = 0.0;
                        } else {
                            self.navigate(-(self.index as isize));
                        }
                    }
                    Key::End => self.navigate(self.files.len() as isize - 1 - self.index as isize),
                    _ => {
                        if let Some(n) = key_number(key) {
                            if (1..=7).contains(&n) {
                                self.set_fit(FITS[n - 1].1);
                            }
                        }
                    }
                }
            }
        }
    }
    fn arrow(&mut self, key: Key, m: egui::Modifiers) {
        let (dx, dy) = match key {
            Key::ArrowLeft => (-1, 0),
            Key::ArrowRight => (1, 0),
            Key::ArrowUp => (0, -1),
            _ => (0, 1),
        };
        if let Some(mut c) = self.selection {
            let delta = self.view_rotation.inverse().vector(Vec2::new(dx as f32, dy as f32));
            let (dx, dy) = (delta.x as i32, delta.y as i32);
            let (w, h) = self.dimensions();
            let amount = if m.shift { 10 } else { 1 };
            let (dx, dy) = (dx * amount, dy * amount);
            if m.ctrl || m.command {
                let r = c.w as f32 / c.h as f32;
                let nh = if dy != 0 {
                    (c.h as i32 + dy).max(1) as u32
                } else {
                    ((c.w as i32 + dx).max(1) as f32 / r).round().max(1.0) as u32
                };
                c.h = nh.min(h - c.y);
                c.w = (c.h as f32 * r).round().max(1.0) as u32;
                if c.w > w - c.x {
                    c.w = w - c.x;
                    c.h = (c.w as f32 / r).round().max(1.0) as u32;
                }
            } else if m.alt {
                c.w = (c.w as i64 + dx as i64).clamp(1, (w - c.x) as i64) as u32;
                c.h = (c.h as i64 + dy as i64).clamp(1, (h - c.y) as i64) as u32;
                self.ratio = None;
            } else {
                let step = if self.lossless {
                    self.jpeg.map(|j| if dx != 0 { j.mcu.0 } else { j.mcu.1 }).unwrap_or(1) as i64
                } else {
                    1
                };
                c.x = (c.x as i64 + dx as i64 * step).clamp(0, (w - c.w) as i64) as u32;
                c.y = (c.y as i64 + dy as i64 * step).clamp(0, (h - c.h) as i64) as u32;
            }
            self.selection = Some(c);
            self.align_selection();
        } else if dx != 0 {
            self.navigate(dx as isize * if m.ctrl { 5 } else { 1 });
        } else {
            self.pan.y -= dy as f32 * 40.0;
        }
    }
    fn page_scroll(&mut self, direction: i32, modifiers: egui::Modifiers, repeat: bool) {
        if self.selection.is_some() {
            self.arrow(if direction > 0 { Key::ArrowDown } else { Key::ArrowUp }, modifiers);
            return;
        }
        if self.loading.is_some() {
            if !repeat {
                self.navigate(direction as isize);
            }
            return;
        }
        let (w, h) = self.view_dimensions();
        let (_, sy) = model::display_scale(
            self.fit,
            (w, h),
            (self.canvas.width(), self.canvas.height()),
            self.zoom,
            self.pixel_ratio,
        );
        let limit = ((h as f32 * sy - self.canvas.height()) / 2.0).max(0.0);
        let (pan, next) = model::page_step(self.pan.y, limit, self.canvas.height(), direction, repeat);
        self.pan.y = pan;
        if next {
            self.navigate(direction as isize);
        }
    }

    fn menus(&mut self, ctx: &egui::Context) {
        let menu = egui::Area::new(egui::Id::new("menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                let font = egui::TextStyle::Button.resolve(ui.style());
                if self.fullscreen {
                    ui.set_opacity(self.fullscreen_chrome_opacity);
                }
                let menu_width = ["Arquivo", "Editar", "Imagem", "Exibir", "Ajuda"]
                    .iter()
                    .map(|label| {
                        ui.painter().layout_no_wrap(t(label), font.clone(), Color32::WHITE).size().x
                            + 2.0 * ui.spacing().button_padding.x
                            + ui.spacing().item_spacing.x
                    })
                    .sum::<f32>();
                ui.set_width(if self.settings.show_toolbar {
                    menu_width.max(self.settings.toolbar_buttons.width())
                } else {
                    menu_width
                });
                self.menu_visuals(ui);
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(4, 2))
                    .show(ui, |ui| {
                        if self.busy
                            || self.loading.is_some()
                            || self.editor.pending()
                            || matches!(self.dialog, Some(Dialog::Delete { .. }))
                        {
                            ui.disable();
                        }
                        egui::menu::bar(ui, |ui| {
                            ui.menu_button(t("Arquivo"), |ui| {
                                if item(ui, "Abrir", "Ctrl+O") {
                                    self.choose_open();
                                }
                                if item(ui, "Salvar imagem", "Ctrl+S") {
                                    self.save_original();
                                }
                                if ui
                                    .add_enabled(
                                        self.image.is_some(),
                                        egui::Button::new(t("Imprimir"))
                                            .shortcut_text(keymap::current_label("Ctrl+P")),
                                    )
                                    .clicked()
                                {
                                    ui.close_menu();
                                    self.print_image(ctx);
                                }
                                if item(ui, "Renomear", "F2") {
                                    if let Some(p) = &self.path {
                                        self.dialog = Some(Dialog::Rename(
                                            p.file_stem().unwrap_or_default().to_string_lossy().into(),
                                            p.extension().unwrap_or_default().to_string_lossy().into_owned(),
                                            true,
                                        ));
                                    }
                                }
                                ui.separator();
                                ui.menu_button(t("Exportar"), |ui| {
                                    for (format, label, shortcut) in [
                                        (Format::Png, "Exportar PNG (sem perdas)".to_owned(), "Q"),
                                        (
                                            Format::Webp,
                                            format!("Exportar WebP (Qld {}%)", self.settings.webp_quality),
                                            "W",
                                        ),
                                        (
                                            Format::Jpeg,
                                            format!("Exportar JPEG (Qld {}%)", self.settings.jpeg_quality),
                                            "E",
                                        ),
                                        (
                                            Format::Jxl,
                                            format!("Exportar JPEG XL (Qld {}%)", self.settings.jxl_quality),
                                            "X",
                                        ),
                                    ] {
                                        if item(ui, &label, shortcut) {
                                            self.export_dialog(format);
                                        }
                                    }
                                });
                                if item(ui, "Converter em lote", "") {
                                    self.dialog = Some(Dialog::Batch {
                                        files: vec![],
                                        dest: self
                                            .path
                                            .as_ref()
                                            .and_then(|p| p.parent())
                                            .unwrap_or(Path::new("."))
                                            .into(),
                                        format: Format::Webp,
                                        quality: 80,
                                        resize: false,
                                        width: "1920".into(),
                                        height: "1080".into(),
                                        proportional: true,
                                        percentage: false,
                                        percent: "50".into(),
                                        rename: false,
                                        name: "image_".into(),
                                        digits: "3".into(),
                                        start: "1".into(),
                                        convert: true,
                                        preserve_ai: false,
                                    });
                                }
                                ui.separator();
                                if item(ui, "Mover arquivo", "F7") {
                                    self.move_file(false);
                                }
                                if item(ui, "Copiar arquivo", "F8") {
                                    self.move_file(true);
                                }
                                if item(ui, "Enviar à lixeira", "Del") {
                                    self.confirm_delete(false);
                                }
                                if item(ui, "Excluir permanentemente", "Shift+Del") {
                                    self.confirm_delete(true);
                                }
                                ui.separator();
                                if item(ui, "Sair", "Esc") {
                                    self.close_program(ctx);
                                }
                            });
                            ui.menu_button(t("Editar"), |ui| {
                                if item(ui, "Desfazer", "Ctrl+Z") {
                                    self.undo(ctx);
                                }
                                if item(ui, "Refazer", "Ctrl+J") {
                                    self.redo(ctx);
                                }
                                ui.separator();
                                if item(ui, "Copiar imagem / seleção", "Ctrl+C") {
                                    self.clipboard_copy();
                                }
                                if item(ui, "Colar como nova imagem", "Ctrl+V") {
                                    self.clipboard_paste(ctx);
                                }
                                if item(ui, "Selecionar imagem inteira", "Ctrl+A") {
                                    let (w, h) = self.dimensions();
                                    self.selection = Some(Crop { x: 0, y: 0, w, h });
                                }
                                if item(ui, "Cancelar seleção", "Esc") {
                                    self.selection = None;
                                    self.lossless = false;
                                }
                                ui.separator();
                                if item(ui, "Procurar na pasta", "Ctrl+F") {
                                    self.dialog = Some(Dialog::Search(String::new()));
                                }
                                if item(ui, "Preferências", "P") {
                                    self.dialog = Some(Dialog::Settings);
                                }
                            });
                            ui.menu_button(t("Imagem"), |ui| {
                                if item(ui, "Criar panorama", "") {
                                    self.panorama_dialog();
                                }
                                ui.separator();
                                if item(ui, "Informações da imagem", "I") {
                                    self.show_information();
                                }
                                ui.separator();
                                ui.menu_button(t("Recortar"), |ui| {
                                    self.crop_choices(ui, false);
                                });
                                let jpeg_crop = self.jpeg.is_some() && !self.dirty;
                                ui.add_enabled_ui(jpeg_crop, |ui| {
                                    ui.menu_button(t("Recorte JPEG sem perdas"), |ui| {
                                        self.crop_choices(ui, true);
                                    });
                                });
                                if item(ui, "Aplicar recorte", "Enter / Ctrl+Y") {
                                    self.apply_crop(ctx);
                                }
                                ui.add_enabled_ui(self.selection.is_some(), |ui| {
                                    if item(ui, "Inverter proporção", "") {
                                        self.invert_crop_ratio();
                                    }
                                });
                                ui.separator();
                                ui.menu_button(t("Transformar"), |ui| {
                                    ui.add_enabled_ui(self.jpeg.is_some() && !self.dirty, |ui| {
                                        ui.menu_button(t("Rotação JPEG sem perdas"), |ui| {
                                            for (label, degrees) in [
                                                ("Girar 90° à direita", 90),
                                                ("Girar 90° à esquerda", 270),
                                                ("Girar 180°", 180),
                                            ] {
                                                if item(ui, label, "") {
                                                    self.rotate_lossless(degrees);
                                                }
                                            }
                                        });
                                    });
                                    if item(ui, "Girar 90° à direita", "") {
                                        self.edit(ctx, image::imageops::rotate90);
                                    }
                                    if item(ui, "Girar 180°", "") {
                                        self.edit(ctx, image::imageops::rotate180);
                                    }
                                    if item(ui, "Girar 90° à esquerda", "") {
                                        self.edit(ctx, image::imageops::rotate270);
                                    }
                                    if item(ui, "Espelhar horizontalmente", "") {
                                        self.edit(ctx, image::imageops::flip_horizontal);
                                    }
                                    if item(ui, "Espelhar verticalmente", "") {
                                        self.edit(ctx, image::imageops::flip_vertical);
                                    }
                                });
                                ui.menu_button(t("Efeitos"), |ui| {
                                    if item(ui, "Preto e branco", "Ctrl+G") {
                                        self.apply_effect(ctx, effects::Effect::Grayscale);
                                    }
                                    if item(ui, "Sépia", "") {
                                        self.apply_effect(ctx, effects::Effect::Sepia);
                                    }
                                    if item(ui, "Negativo", "") {
                                        self.apply_effect(ctx, effects::Effect::Negative);
                                    }
                                    for (label, effect) in [
                                        (
                                            "Brilho e contraste",
                                            effects::Effect::BrightnessContrast {
                                                brightness: 0.0,
                                                contrast: 0.0,
                                            },
                                        ),
                                        ("Saturação", effects::Effect::Saturation(100.0)),
                                        ("Tons quentes ou frios", effects::Effect::Temperature(0.0)),
                                        ("Posterizar", effects::Effect::Posterize(4)),
                                    ] {
                                        if item(ui, label, "") {
                                            if let Some(image) = &self.image {
                                                self.dialog = Some(Dialog::Effect(effects::Adjustment::new(
                                                    image, effect,
                                                )));
                                            }
                                        }
                                    }
                                });
                                if item(ui, "Redimensionar", "Ctrl+R") {
                                    let (w, h) = self.dimensions();
                                    self.dialog = Some(Dialog::Resize(w.to_string(), h.to_string(), true));
                                }
                            });
                            ui.menu_button(t("Exibir"), |ui| {
                                if self.animation.is_some()
                                    && ui
                                        .checkbox(&mut self.animation_paused, t("Pausar animação GIF"))
                                        .changed()
                                {
                                    self.animation_loops = 0;
                                }
                                ui.checkbox(&mut self.settings.show_toolbar, t("Barra de ferramentas"));
                                ui.checkbox(
                                    &mut self.editor.enabled,
                                    format!("{} (F12)", t("Painel de pintura")),
                                );
                                ui.checkbox(&mut self.settings.show_status_bar, t("Barra de status"));
                                if ui
                                    .checkbox(&mut self.settings.show_title_bar, t("Barra de título"))
                                    .changed()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                                        self.settings.show_title_bar,
                                    ));
                                }
                                ui.separator();
                                self.view_rotation_menu(ui);
                                if item(ui, "Recarregar imagem e pasta", "F5") {
                                    if let Some(p) = self.source_path() {
                                        self.open(p);
                                    }
                                }
                                if item(
                                    ui,
                                    if self.slide {
                                        "Parar apresentação"
                                    } else {
                                        "Iniciar apresentação"
                                    },
                                    "Ctrl+W",
                                ) {
                                    self.slide = !self.slide;
                                    self.last_slide = Instant::now();
                                }
                                if self.slide
                                    && item(ui, if self.paused { "Continuar" } else { "Pausar" }, "F9")
                                {
                                    self.paused = !self.paused;
                                }

                                ui.separator();

                                if item(ui, "Tela cheia / janela", "Enter / F") {
                                    self.toggle_fullscreen(ctx);
                                }
                                ui.menu_button(t("Zoom"), |ui| {
                                    if item(ui, "Ampliar", "+ / =") {
                                        self.zoom_by(1.25);
                                    }
                                    if item(ui, "Reduzir", "−") {
                                        self.zoom_by(0.8);
                                    }
                                    ui.separator();
                                    for (label, fit) in FITS {
                                        if item(ui, label, "") {
                                            self.set_fit(fit);
                                        }
                                    }
                                });
                            });
                            ui.menu_button(t("Ajuda"), |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                let font = egui::TextStyle::Button.resolve(ui.style());
                                let measure = |text: String| {
                                    ui.painter()
                                        .layout_no_wrap(text, font.clone(), ui.visuals().text_color())
                                        .size()
                                        .x
                                };
                                let width = (measure(t("Atalhos"))
                                    + measure(keymap::current_label("F1"))
                                    + ui.spacing().item_spacing.x)
                                    .max(measure(t("Sobre")))
                                    + 2.0 * ui.spacing().button_padding.x
                                    + 4.0;
                                ui.set_width(width);
                                if item(ui, "Atalhos", "F1") {
                                    self.dialog = Some(Dialog::Help);
                                }
                                if item(ui, "Sobre", "") {
                                    self.dialog = Some(Dialog::About);
                                }
                            });
                        });
                    });
            });
        self.menu_bottom = menu.response.rect.bottom();
        self.chrome_rect = menu.response.rect;
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_toolbar {
            return;
        }
        let toolbar = egui::Area::new(egui::Id::new("compact_toolbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(0.0, self.menu_bottom))
            .show(ctx, |ui| {
                self.menu_visuals(ui);
                if self.fullscreen {
                    ui.set_opacity(self.fullscreen_chrome_opacity);
                }
                ui.set_width(self.settings.toolbar_buttons.width());
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.spacing_mut().interact_size.y = TOOLBAR_BUTTON_SIZE;
                egui::Frame::new().fill(ui.visuals().panel_fill).show(ui, |ui| {
                    ui.add_enabled_ui(
                        !self.busy
                            && !self.editor.pending()
                            && self.loading.is_none()
                            && self.dialog.is_none()
                            && self.error.is_none(),
                        |ui| {
                            ui.horizontal(|ui| {
                                let loaded = self.image.is_some();
                                if self.settings.toolbar_buttons.open && tool_button(ui, "Abrir", true) {
                                    self.choose_open();
                                }
                                if self.settings.toolbar_buttons.save && tool_button(ui, "Salvar", loaded) {
                                    self.save_original();
                                }
                                if self.settings.toolbar_buttons.previous
                                    && tool_button(ui, "Anterior", !self.files.is_empty())
                                {
                                    self.navigate(-1);
                                }
                                if self.settings.toolbar_buttons.next
                                    && tool_button(ui, "Próxima", !self.files.is_empty())
                                {
                                    self.navigate(1);
                                }
                                if self.settings.toolbar_buttons.zoom_out && tool_button(ui, "−", loaded) {
                                    self.zoom_by(0.8);
                                }
                                if self.settings.toolbar_buttons.zoom_in && tool_button(ui, "+", loaded) {
                                    self.zoom_by(1.25);
                                }
                                if self.settings.toolbar_buttons.recycle
                                    && tool_button(ui, "Enviar à lixeira", self.path.is_some())
                                {
                                    self.confirm_delete(false);
                                }
                                if tool_button(ui, "1:1", loaded) {
                                    self.set_fit(Fit::Original);
                                }
                                if tool_button(ui, "Ajustar", loaded) {
                                    self.set_fit(Fit::All);
                                }

                                if tool_button(ui, "Tela cheia / janela", true) {
                                    self.toggle_fullscreen(ctx);
                                }
                                if tool_button(
                                    ui,
                                    if self.slide {
                                        "Parar apresentação"
                                    } else {
                                        "Iniciar apresentação"
                                    },
                                    !self.files.is_empty(),
                                ) {
                                    self.slide = !self.slide;
                                    self.last_slide = Instant::now();
                                }
                                if self.settings.toolbar_buttons.information
                                    && tool_button(ui, "Informações da imagem", loaded)
                                {
                                    self.show_information();
                                }
                            });
                        },
                    );
                });
            });
        self.chrome_rect = self.chrome_rect.union(toolbar.response.rect);
    }

    fn status_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar").exact_height(26.0).show_animated(
            ctx,
            self.settings.show_status_bar,
            |ui| {
                egui::ScrollArea::horizontal().id_salt("status_scroll").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if self.busy || self.loading.is_some() {
                            ui.spinner();
                            ui.label(t("Carregando"));
                        }
                        if let Some(im) = &self.image {
                            let (w, h) = im.dimensions();
                            ui.add_sized([180.0, 18.0], egui::Label::new(self.display_name()).truncate())
                                .on_hover_text(self.display_name());
                            ui.separator();
                            ui.label(format!("{w} × {h} px"));
                            ui.separator();
                            if !self.files.is_empty() {
                                ui.label(format!("{}/{}", self.index + 1, self.files.len()));
                                ui.separator();
                            }
                            // Use this frame's remaining canvas size, including the optional bars.
                            let rect = self.canvas;
                            let (sx, sy) = model::display_scale(
                                self.fit,
                                self.view_dimensions(),
                                (rect.width(), rect.height()),
                                self.zoom,
                                self.pixel_ratio,
                            );
                            ui.label(if (sx - sy).abs() < 0.001 {
                                format!("{:.1}%", sx * self.pixel_ratio * 100.0)
                            } else {
                                format!(
                                    "{:.1}% × {:.1}%",
                                    sx * self.pixel_ratio * 100.0,
                                    sy * self.pixel_ratio * 100.0
                                )
                            });
                            ui.separator();
                            if let Some(bytes) = self.file_bytes {
                                ui.label(format!("{}: {}", t("Arquivo"), human_bytes(bytes)));
                            }
                            ui.label(format!("RAM: {}", human_bytes(w as u64 * h as u64 * 4)));
                            ui.separator();
                            ui.label(format!(
                                "{}: {}",
                                t("Criado em"),
                                self.created.as_deref().unwrap_or("—")
                            ))
                            .on_hover_text(t("Data de criação do arquivo no sistema"));
                            if self.has_alpha {
                                ui.label(t("Transparência"));
                            }
                            if self.dirty {
                                ui.separator();
                                ui.label(t("Modificada"));
                            }
                        } else {
                            ui.label(t("Nenhuma imagem aberta"));
                        }
                    });
                });
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_input(
        &mut self,
        ctx: &egui::Context,
        ui: &egui::Ui,
        response: &egui::Response,
        shown: Rect,
        source_shown: Rect,
        sx: f32,
        sy: f32,
    ) {
        if self.busy || self.loading.is_some() || self.dialog.is_some() || self.error.is_some() {
            return;
        }
        if self.editor.tool == paint::Tool::Hand {
            if response.hovered() || response.dragged_by(egui::PointerButton::Primary) {
                ctx.set_cursor_icon(if response.dragged_by(egui::PointerButton::Primary) {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            }
            return;
        }
        let Some(im) = self.image.clone() else {
            return;
        };
        let (scale_x, scale_y) = if self.view_rotation.swapped() { (sy, sx) } else { (sx, sy) };
        let source_point = |p: Pos2| {
            let p = self.view_rotation.inverse().point(p, shown.center());
            [
                ((p.x - source_shown.left()) / scale_x).clamp(0.0, im.width() as f32 - 0.001),
                ((p.y - source_shown.top()) / scale_y).clamp(0.0, im.height() as f32 - 0.001),
            ]
        };
        let unfocused = ctx.input(|i| i.viewport().focused == Some(false));
        let fallback = self.editor.last.map(|p| {
            self.view_rotation
                .point(source_shown.min + Vec2::new(p[0] * scale_x, p[1] * scale_y), shown.center())
        });
        let pointer = ctx.input(|i| i.pointer.interact_pos()).or(fallback);
        let pressed = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
        let released = unfocused || ctx.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
        let hovered = response.hovered() && pointer.is_some_and(|p| shown.contains(p));
        if self.editor.adjust_brush(ctx, ui, hovered, sx.abs().max(0.001), sy.abs().max(0.001)) {
            return;
        }
        if hovered {
            if let Some(p) = pointer {
                if !(self.editor.start.is_some()
                    && self.editor.tool == paint::Tool::Brush
                    && ctx.input(|i| i.modifiers.shift))
                {
                    self.editor.cursor(ui.painter(), p, sx, sy);
                }
            }
            if matches!(
                self.editor.tool,
                paint::Tool::Brush | paint::Tool::Heal | paint::Tool::Remove | paint::Tool::Clone
            ) {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            } else {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
        if self.editor.tool == paint::Tool::Text {
            if self.editor.text.is_none() && pressed && hovered {
                let p = source_point(pointer.unwrap());
                let mut text = text_layer::TextLayer::new(&im, self.editor.color);
                text.position = [p[0].round() as i32, p[1].round() as i32];
                self.editor.text = Some(text);
                self.slide = false;
                self.animation_paused = true;
                ctx.request_repaint();
            }
            if self
                .editor
                .text
                .as_ref()
                .is_some_and(|text| !text.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, &im)))
            {
                self.editor.text = None;
            }
            if let Some(text) = &mut self.editor.text {
                text.canvas(
                    ctx,
                    ui,
                    response,
                    source_shown,
                    shown,
                    Vec2::new(scale_x, scale_y),
                    self.view_rotation,
                    im.dimensions(),
                );
            }
            return;
        }
        if self.editor.tool == paint::Tool::Select {
            self.selection = None;
            if pressed && hovered {
                self.slide = false;
                self.animation_paused = true;
            }
            self.editor.selection_input(
                ctx,
                ui,
                response,
                &im,
                shown,
                source_shown,
                Vec2::new(scale_x, scale_y),
                self.view_rotation,
                &self.checker_texture,
                Color32::from_rgb(
                    self.settings.screen_color[0],
                    self.settings.screen_color[1],
                    self.settings.screen_color[2],
                ),
                self.settings.checkerboard,
            );
            return;
        }
        if self.editor.tool == paint::Tool::Clone {
            if !self
                .editor
                .clone_image
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .is_some_and(|source| Arc::ptr_eq(&source, &im))
            {
                self.editor.clone_origin = None;
                self.editor.clone_image = None;
            }
            if let Some(origin) = self.editor.clone_origin {
                let source = if self.editor.start.is_some() {
                    let last = self.editor.last.unwrap_or(origin);
                    let offset = self.editor.clone_offset.unwrap_or([0.0; 2]);
                    [last[0] + offset[0], last[1] + offset[1]]
                } else {
                    origin
                };
                let pos = self.view_rotation.point(
                    source_shown.min + Vec2::new(source[0] * scale_x, source[1] * scale_y),
                    shown.center(),
                );
                for (width, color) in [(3.0_f32, Color32::BLACK), (1.0_f32, Color32::WHITE)] {
                    let stroke = Stroke::new(width, color);
                    ui.painter().line_segment([pos - Vec2::new(6.0, 0.0), pos + Vec2::new(6.0, 0.0)], stroke);
                    ui.painter().line_segment([pos - Vec2::new(0.0, 6.0), pos + Vec2::new(0.0, 6.0)], stroke);
                }
            }
        }
        if pressed && hovered {
            let origin = ctx
                .input(|i| {
                    i.events
                        .iter()
                        .find_map(|event| match event {
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                ..
                            } => Some(*pos),
                            _ => None,
                        })
                        .or_else(|| i.pointer.press_origin())
                })
                .unwrap_or(pointer.unwrap());
            let point = source_point(origin);
            if self.editor.tool == paint::Tool::Eyedropper {
                self.editor.color = paint::sample(&im, point);
                return;
            }
            if self.editor.tool == paint::Tool::Clone {
                if ctx.input(|i| i.modifiers.alt) {
                    self.editor.clone_origin = Some(point);
                    self.editor.clone_image = Some(Arc::downgrade(&im));
                    return;
                }
                if !self
                    .editor
                    .clone_image
                    .as_ref()
                    .and_then(std::sync::Weak::upgrade)
                    .is_some_and(|source| Arc::ptr_eq(&source, &im))
                {
                    self.editor.clone_origin = None;
                }
                let Some(source) = self.editor.clone_origin else {
                    self.toast("Alt+clique define a origem do carimbo.");
                    return;
                };
                self.editor.clone_offset = Some([source[0] - point[0], source[1] - point[1]]);
            }
            self.selection = None;
            self.drag_start = None;
            self.slide = false;
            self.animation_paused = true;
            self.editor.start = Some(point);
            self.editor.last = Some(point);
            self.editor.path = vec![point];
            if matches!(self.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
                self.editor.begin_brush(ctx, &im);
                self.editor.stroke(&im, point, point);
            }
        }
        if let (Some(start), Some(p)) = (self.editor.start, pointer) {
            let shift = ctx.input(|i| i.modifiers.shift);
            let mut screen_point = p;
            if shift && matches!(self.editor.tool, paint::Tool::Arrow | paint::Tool::Line) {
                let a = self.view_rotation.point(
                    source_shown.min + Vec2::new(start[0] * scale_x, start[1] * scale_y),
                    shown.center(),
                );
                let snapped = paint::constrain([a.x, a.y], [p.x, p.y], true);
                screen_point = Pos2::new(snapped[0], snapped[1]);
            }
            if shift && self.editor.tool == paint::Tool::Brush {
                let anchor = *self.editor.constraint_anchor.get_or_insert_with(|| {
                    let last = self.editor.last.unwrap_or(start);
                    let a = self.view_rotation.point(
                        source_shown.min + Vec2::new(last[0] * scale_x, last[1] * scale_y),
                        shown.center(),
                    );
                    [a.x, a.y]
                });
                let dx = p.x - anchor[0];
                let dy = p.y - anchor[1];
                if self.editor.constraint_axis.is_none() && dx.abs().max(dy.abs()) > 1.0 {
                    self.editor.constraint_axis = Some(dx.abs() >= dy.abs());
                }
                screen_point = if self.editor.constraint_axis.unwrap_or(true) {
                    Pos2::new(p.x, anchor[1])
                } else {
                    Pos2::new(anchor[0], p.y)
                };
            } else {
                self.editor.constraint_anchor = None;
                self.editor.constraint_axis = None;
            }
            let mut point = source_point(screen_point);
            if ctx.input(|i| i.modifiers.shift)
                && matches!(self.editor.tool, paint::Tool::Rectangle | paint::Tool::Ellipse)
            {
                let dx = point[0] - start[0];
                let dy = point[1] - start[1];
                let side = dx.abs().min(dy.abs());
                point = [start[0] + side * dx.signum(), start[1] + side * dy.signum()];
            }
            if shift && self.editor.tool == paint::Tool::Brush {
                let cursor = self.view_rotation.point(
                    source_shown.min + Vec2::new(point[0] * scale_x, point[1] * scale_y),
                    shown.center(),
                );
                self.editor.cursor(ui.painter(), cursor, sx, sy);
            }
            if let Some(last) = self.editor.last {
                if point != last {
                    if matches!(self.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
                        self.editor.stroke(&im, last, point);
                    }
                    if matches!(self.editor.tool, paint::Tool::Heal | paint::Tool::Remove) {
                        self.editor.path.push(point);
                    }
                }
            }
            self.editor.last = Some(point);
            if matches!(self.editor.tool, paint::Tool::Rectangle | paint::Tool::Ellipse) {
                let a = source_shown.min + Vec2::new(start[0] * scale_x, start[1] * scale_y);
                let b = source_shown.min + Vec2::new(point[0] * scale_x, point[1] * scale_y);
                let bounds = self.view_rotation.rect(Rect::from_two_pos(a, b), shown.center());
                self.editor.shape_preview(ui.painter(), bounds, (scale_x * scale_y).sqrt());
            }
            if matches!(self.editor.tool, paint::Tool::Heal | paint::Tool::Remove) {
                self.editor.heal_preview.paint(
                    ctx,
                    ui.painter(),
                    &self.editor.path,
                    self.editor.diameter,
                    im.dimensions(),
                    source_shown,
                    shown,
                    Vec2::new(scale_x, scale_y),
                    self.view_rotation,
                );
            }
            if matches!(self.editor.tool, paint::Tool::Arrow | paint::Tool::Line) {
                let segments = if self.editor.tool == paint::Tool::Line {
                    vec![[start, point]]
                } else {
                    paint::arrow_segments(start, point, self.editor.diameter)
                };
                for [a, b] in segments {
                    let a = self
                        .view_rotation
                        .point(source_shown.min + Vec2::new(a[0] * scale_x, a[1] * scale_y), shown.center());
                    let b = self
                        .view_rotation
                        .point(source_shown.min + Vec2::new(b[0] * scale_x, b[1] * scale_y), shown.center());
                    ui.painter().line_segment(
                        [a, b],
                        Stroke::new(
                            self.editor.diameter * (scale_x * scale_y).sqrt(),
                            Color32::from_rgb(
                                self.editor.color[0],
                                self.editor.color[1],
                                self.editor.color[2],
                            ),
                        ),
                    );
                }
            }
            ctx.request_repaint();
            if released {
                if matches!(self.editor.tool, paint::Tool::Brush | paint::Tool::Clone) {
                    if let Some(pixels) = self.editor.pixels.take() {
                        self.commit_paint(ctx, pixels);
                    }
                    if self.editor.tool == paint::Tool::Clone {
                        self.editor.clone_image = self.image.as_ref().map(Arc::downgrade);
                    }
                } else {
                    let tool = self.editor.tool;
                    let diameter = self.editor.diameter;
                    let color = self.editor.color;
                    let fill = self.editor.filled.then_some(self.editor.fill_color);
                    let tolerance = self.editor.tolerance;
                    let path = std::mem::take(&mut self.editor.path);
                    self.busy = true;
                    let tx = self.tx.clone();
                    let context = ctx.clone();
                    std::thread::spawn(move || {
                        let mut pixels = (*im).clone();
                        let mut result = Ok(());
                        match tool {
                            paint::Tool::Line => {
                                paint::brush(&mut pixels, start, point, diameter, 1.0, color);
                            }
                            paint::Tool::Arrow => paint::arrow(&mut pixels, start, point, diameter, color),
                            paint::Tool::Bucket => paint::fill(&mut pixels, start, color, tolerance),
                            paint::Tool::Heal => {
                                result = paint::heal(&mut pixels, &path, diameter);
                            }
                            paint::Tool::Remove => {
                                result = remove::apply(&mut pixels, &path, diameter);
                            }
                            paint::Tool::Rectangle | paint::Tool::Ellipse => paint::shape(
                                &mut pixels,
                                start,
                                point,
                                diameter,
                                color,
                                tool == paint::Tool::Ellipse,
                                fill,
                            ),
                            _ => {}
                        }
                        let _ = tx.send(Message::Painted(im, result.map(|_| pixels)));
                        context.request_repaint();
                    });
                }
                self.editor.reset_gesture();
            }
        }
    }
    fn canvas(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(
                self.settings.screen_color[0],
                self.settings.screen_color[1],
                self.settings.screen_color[2],
            )))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                self.canvas = rect;
                let response = ui.allocate_rect(
                    rect,
                    if self.loading.is_none() { Sense::click_and_drag() } else { Sense::hover() },
                );
                let editing =
                    self.editor.enabled && !self.fullscreen && self.editor.tool != paint::Tool::Crop;
                let display_image = self.image.clone();
                if let (Some(im), Some(texture)) = (&display_image, &self.texture) {
                    let source_dimensions = im.dimensions();
                    let (w, h) = self.view_rotation.dimensions(source_dimensions);
                    let mut view_selection =
                        self.selection.map(|c| self.view_rotation.crop(c, source_dimensions));
                    let mut view_ratio =
                        self.ratio.map(|r| if self.view_rotation.swapped() { 1.0 / r } else { r });
                    let (sx, sy) = model::display_scale(
                        self.fit,
                        (w, h),
                        (rect.width(), rect.height()),
                        self.zoom,
                        self.pixel_ratio,
                    );
                    let size = Vec2::new(w as f32 * sx, h as f32 * sy);
                    let limit = Vec2::new(
                        ((size.x - rect.width()) / 2.0).max(0.0),
                        ((size.y - rect.height()) / 2.0).max(0.0),
                    );
                    if self.align_view {
                        let (x, y) = model::initial_pan(
                            (size.x, size.y),
                            (rect.width(), rect.height()),
                            self.settings.zoom_top_left,
                            self.fit,
                        );
                        self.pan = Vec2::new(x, y);
                        self.align_view = false;
                    }
                    if editing
                        && self.editor.tool == paint::Tool::Hand
                        && !self.busy
                        && self.loading.is_none()
                        && self.dialog.is_none()
                        && self.error.is_none()
                        && response.dragged_by(egui::PointerButton::Primary)
                    {
                        self.pan += ctx.input(|i| i.pointer.delta());
                    }
                    self.pan.x = self.pan.x.clamp(-limit.x, limit.x);
                    self.pan.y = self.pan.y.clamp(-limit.y, limit.y);
                    let shown = Rect::from_center_size(rect.center() + self.pan, size);
                    let shown = Rect::from_min_size(
                        Pos2::new(
                            (shown.min.x * ctx.pixels_per_point()).round() / ctx.pixels_per_point(),
                            (shown.min.y * ctx.pixels_per_point()).round() / ctx.pixels_per_point(),
                        ),
                        shown.size(),
                    );
                    self.shown = shown;
                    if self.settings.checkerboard && self.has_alpha {
                        ui.painter().image(
                            self.checker_texture.id(),
                            shown,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(size.x / 32.0, size.y / 32.0)),
                            Color32::WHITE,
                        );
                    }
                    let source_shown = if self.view_rotation.swapped() {
                        Rect::from_center_size(shown.center(), Vec2::new(size.y, size.x))
                    } else {
                        shown
                    };
                    let preview_scale = texture.size()[0] as f32 / source_dimensions.0 as f32;
                    let settled = self.loading.is_none()
                        && self.last_navigation.elapsed() >= Duration::from_millis(150);
                    if self.last_navigation.elapsed() < Duration::from_millis(150) {
                        ctx.request_repaint_after(
                            Duration::from_millis(150).saturating_sub(self.last_navigation.elapsed()),
                        );
                    }
                    if self.editor.texture.is_none()
                        && self.loading.is_none()
                        && ((settled && self.fit == Fit::Large && sx * ctx.pixels_per_point() < 0.999)
                            || sx * ctx.pixels_per_point() > preview_scale * 1.01
                            || sy * ctx.pixels_per_point()
                                > texture.size()[1] as f32 / source_dimensions.1 as f32 * 1.01)
                    {
                        self.tiles.draw(
                            ctx,
                            ui.painter(),
                            im.clone(),
                            source_shown,
                            rect,
                            texture.id(),
                            self.view_rotation,
                        );
                    } else {
                        self.view_rotation.paint(
                            ui.painter(),
                            self.editor.texture.as_ref().unwrap_or(texture).id(),
                            source_shown,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            shown.center(),
                        );
                    }
                    if !editing && response.clicked_by(egui::PointerButton::Primary) {
                        if let (Some(crop), Some(pointer)) = (view_selection, response.interact_pointer_pos())
                        {
                            let selection_rect = Rect::from_min_size(
                                shown.min + Vec2::new(crop.x as f32 * sx, crop.y as f32 * sy),
                                Vec2::new(crop.w as f32 * sx, crop.h as f32 * sy),
                            );
                            // Keep the resize handles clickable just outside the border.
                            if !selection_rect.expand(10.0).contains(pointer) {
                                view_selection = None;
                                self.lossless = false;
                                self.drag_start = None;
                            }
                        }
                    }
                    let mut free_selection_started = false;
                    if !editing
                        && !self.fullscreen
                        && !self.busy
                        && self.loading.is_none()
                        && matches!(self.fit, Fit::Large | Fit::All)
                        && response.drag_started_by(egui::PointerButton::Primary)
                    {
                        if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
                            let touches_selection = view_selection.is_some_and(|crop| {
                                Rect::from_min_size(
                                    shown.min + Vec2::new(crop.x as f32 * sx, crop.y as f32 * sy),
                                    Vec2::new(crop.w as f32 * sx, crop.h as f32 * sy),
                                )
                                .expand(14.0)
                                .contains(origin)
                            });
                            if shown.contains(origin) && !touches_selection {
                                let crop = Crop {
                                    x: ((origin.x - shown.min.x) / sx)
                                        .floor()
                                        .clamp(0.0, w.saturating_sub(1) as f32)
                                        as u32,
                                    y: ((origin.y - shown.min.y) / sy)
                                        .floor()
                                        .clamp(0.0, h.saturating_sub(1) as f32)
                                        as u32,
                                    w: 1,
                                    h: 1,
                                };
                                if !(self.editor.enabled && self.editor.tool == paint::Tool::Crop) {
                                    view_ratio = None;
                                }
                                self.lossless = false;
                                view_selection = Some(crop);
                                self.drag_start = Some((origin, crop, 0));
                                free_selection_started = true;
                            }
                        }
                    }
                    if !editing {
                        if let Some(c) = view_selection {
                            let sel = Rect::from_min_size(
                                shown.min + Vec2::new(c.x as f32 * sx, c.y as f32 * sy),
                                Vec2::new(c.w as f32 * sx, c.h as f32 * sy),
                            );
                            let dark = Color32::from_black_alpha(145);
                            for r in [
                                Rect::from_min_max(shown.min, Pos2::new(shown.max.x, sel.min.y)),
                                Rect::from_min_max(Pos2::new(shown.min.x, sel.max.y), shown.max),
                                Rect::from_min_max(
                                    Pos2::new(shown.min.x, sel.min.y),
                                    Pos2::new(sel.min.x, sel.max.y),
                                ),
                                Rect::from_min_max(
                                    Pos2::new(sel.max.x, sel.min.y),
                                    Pos2::new(shown.max.x, sel.max.y),
                                ),
                            ] {
                                ui.painter().rect_filled(r, 0.0, dark);
                            }
                            ui.painter().rect_stroke(
                                sel,
                                0.0,
                                Stroke::new(1.0_f32, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                            for fraction in [1.0 / 3.0, 2.0 / 3.0] {
                                let x = sel.left() + sel.width() * fraction;
                                let y = sel.top() + sel.height() * fraction;
                                for line in [
                                    [Pos2::new(x, sel.top()), Pos2::new(x, sel.bottom())],
                                    [Pos2::new(sel.left(), y), Pos2::new(sel.right(), y)],
                                ] {
                                    ui.painter().line_segment(
                                        line,
                                        Stroke::new(2.0_f32, Color32::from_black_alpha(120)),
                                    );
                                    ui.painter().line_segment(
                                        line,
                                        Stroke::new(1.0_f32, Color32::from_white_alpha(180)),
                                    );
                                }
                            }
                            let handle = (sel.width().min(sel.height()) * 0.12).clamp(8.0, 24.0);
                            for (pos, dx, dy) in [
                                (sel.left_top(), 1.0, 1.0),
                                (sel.right_top(), -1.0, 1.0),
                                (sel.left_bottom(), 1.0, -1.0),
                                (sel.right_bottom(), -1.0, -1.0),
                            ] {
                                let points = vec![
                                    pos + Vec2::new(dx * handle, 0.0),
                                    pos,
                                    pos + Vec2::new(0.0, dy * handle),
                                ];
                                ui.painter().add(egui::Shape::line(
                                    points.clone(),
                                    Stroke::new(7.0_f32, Color32::from_black_alpha(150)),
                                ));
                                ui.painter()
                                    .add(egui::Shape::line(points, Stroke::new(5.0_f32, Color32::WHITE)));
                            }
                            for (pos, horizontal) in [
                                (sel.center_top(), true),
                                (sel.center_bottom(), true),
                                (sel.left_center(), false),
                                (sel.right_center(), false),
                            ] {
                                let d =
                                    if horizontal { Vec2::new(handle, 0.0) } else { Vec2::new(0.0, handle) };
                                ui.painter().line_segment(
                                    [pos - d, pos + d],
                                    Stroke::new(7.0_f32, Color32::from_black_alpha(150)),
                                );
                                ui.painter()
                                    .line_segment([pos - d, pos + d], Stroke::new(5.0_f32, Color32::WHITE));
                            }
                            let actual = c.w as f32 / c.h as f32;
                            let label = format!(
                                "{} × {}{}",
                                c.w,
                                c.h,
                                if self.lossless {
                                    format!(" · JPEG sem perdas · proporção {actual:.4}")
                                } else {
                                    String::new()
                                }
                            );
                            let label = t(&label);
                            let pos = sel.min + Vec2::new(6.0, 6.0);
                            let font = egui::FontId::monospace(14.0);
                            for offset in [
                                Vec2::new(-1.0, 0.0),
                                Vec2::new(1.0, 0.0),
                                Vec2::new(0.0, -1.0),
                                Vec2::new(0.0, 1.0),
                            ] {
                                ui.painter().text(
                                    pos + offset,
                                    egui::Align2::LEFT_TOP,
                                    &label,
                                    font.clone(),
                                    Color32::BLACK,
                                );
                            }
                            ui.painter().text(pos, egui::Align2::LEFT_TOP, label, font, Color32::WHITE);
                            if response.drag_started_by(egui::PointerButton::Primary)
                                && !free_selection_started
                            {
                                if let Some(p) = response.interact_pointer_pos() {
                                    let corner = [
                                        sel.left_top(),
                                        sel.right_top(),
                                        sel.left_bottom(),
                                        sel.right_bottom(),
                                    ]
                                    .iter()
                                    .position(|q| q.distance(p) < 14.0);
                                    let edge = if p.y >= sel.top() - 10.0
                                        && p.y <= sel.bottom() + 10.0
                                        && (p.x - sel.left()).abs() < 10.0
                                    {
                                        Some(6)
                                    } else if p.y >= sel.top() - 10.0
                                        && p.y <= sel.bottom() + 10.0
                                        && (p.x - sel.right()).abs() < 10.0
                                    {
                                        Some(7)
                                    } else if p.x >= sel.left() - 10.0
                                        && p.x <= sel.right() + 10.0
                                        && (p.y - sel.top()).abs() < 10.0
                                    {
                                        Some(8)
                                    } else if p.x >= sel.left() - 10.0
                                        && p.x <= sel.right() + 10.0
                                        && (p.y - sel.bottom()).abs() < 10.0
                                    {
                                        Some(9)
                                    } else {
                                        None
                                    };
                                    self.drag_start = Some((
                                        p,
                                        c,
                                        corner.map(|n| n as u8 + 2).or(edge).unwrap_or(if sel.contains(p) {
                                            1
                                        } else {
                                            0
                                        }),
                                    ));
                                }
                            }
                            if response.dragged_by(egui::PointerButton::Primary) {
                                if let (Some((start, original, kind)), Some(p)) =
                                    (self.drag_start, response.interact_pointer_pos())
                                {
                                    let dx = ((p.x - start.x) / sx).round() as i64;
                                    let dy = ((p.y - start.y) / sy).round() as i64;
                                    let mut c = original;
                                    if kind == 1 {
                                        c.x = (original.x as i64 + dx).clamp(0, (w - c.w) as i64) as u32;
                                        c.y = (original.y as i64 + dy).clamp(0, (h - c.h) as i64) as u32;
                                    } else if (2..=9).contains(&kind) && ctx.input(|i| i.modifiers.alt) {
                                        c = original.resize_centered(kind, dx, dy, w, h, view_ratio);
                                    } else if kind >= 6 {
                                        c = original.resize_side(
                                            kind,
                                            if kind == 6 || kind == 7 { dx } else { dy },
                                            w,
                                            h,
                                            view_ratio,
                                        );
                                    } else {
                                        let anchor = if kind >= 2 {
                                            match kind {
                                                2 => (original.x + original.w, original.y + original.h),
                                                3 => (original.x, original.y + original.h),
                                                4 => (original.x + original.w, original.y),
                                                _ => (original.x, original.y),
                                            }
                                        } else {
                                            (
                                                ((start.x - shown.min.x) / sx).clamp(0.0, w as f32) as u32,
                                                ((start.y - shown.min.y) / sy).clamp(0.0, h as f32) as u32,
                                            )
                                        };
                                        let px = ((p.x - shown.min.x) / sx).clamp(0.0, w as f32) as u32;
                                        let py = ((p.y - shown.min.y) / sy).clamp(0.0, h as f32) as u32;
                                        let mut cw = anchor.0.abs_diff(px).max(1);
                                        let mut ch = anchor.1.abs_diff(py).max(1);
                                        if let Some(r) = view_ratio {
                                            if cw as f32 / ch as f32 > r {
                                                cw = (ch as f32 * r).round().max(1.0) as u32;
                                            } else {
                                                ch = (cw as f32 / r).round().max(1.0) as u32;
                                            }
                                        }
                                        c = Crop {
                                            x: if px < anchor.0 {
                                                anchor.0.saturating_sub(cw)
                                            } else {
                                                anchor.0
                                            },
                                            y: if py < anchor.1 {
                                                anchor.1.saturating_sub(ch)
                                            } else {
                                                anchor.1
                                            },
                                            w: cw,
                                            h: ch,
                                        };
                                    }
                                    view_selection = Some(c);
                                }
                            }
                        } else if response.dragged() {
                            self.pan += ctx.input(|i| i.pointer.delta());
                        }
                        if response.drag_stopped() {
                            self.drag_start = None;
                        }
                        self.selection = view_selection
                            .map(|c| self.view_rotation.inverse().crop(c.bounded(w, h), (w, h)));
                        self.ratio =
                            view_ratio.map(|r| if self.view_rotation.swapped() { 1.0 / r } else { r });
                        self.align_selection();
                    }
                    if editing {
                        self.paint_input(ctx, ui, &response, shown, source_shown, sx, sy);
                    }
                    if response.hovered() {
                        let (scroll, modifiers) = ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers));
                        if scroll != 0.0 {
                            match model::wheel_action(self.wheel_fit, modifiers.ctrl, modifiers.alt) {
                                model::WheelAction::Zoom => {
                                    if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos()) {
                                        self.zoom_at_pointer(
                                            if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 },
                                            pointer,
                                        );
                                    }
                                }
                                model::WheelAction::Pan => {
                                    self.pan.y = (self.pan.y + scroll).clamp(-limit.y, limit.y)
                                }
                                model::WheelAction::Navigate => {
                                    if !self.editor.enabled {
                                        self.navigate(if scroll > 0.0 { -1 } else { 1 });
                                    }
                                }
                            }
                        }
                    }
                    if !editing && response.double_clicked() {
                        self.toggle_fullscreen(ctx);
                    }
                    if !(editing && (self.editor.suppress_context || ctx.input(|i| i.modifiers.alt))) {
                        response.context_menu(|ui| {
                            self.menu_visuals(ui);
                            if self.loading.is_some() || self.editor.pending() {
                                ui.disable();
                            }
                            if self.fullscreen {
                                if item(ui, "Sair da tela cheia", "") {
                                    self.toggle_fullscreen(ctx);
                                }
                                ui.menu_button(t("Modo de zoom"), |ui| {
                                    for (label, fit) in FITS {
                                        if item(ui, label, "") {
                                            self.set_fit(fit);
                                        }
                                    }
                                });
                                if item(
                                    ui,
                                    if self.slide {
                                        "Parar apresentação"
                                    } else {
                                        "Iniciar apresentação"
                                    },
                                    "Ctrl+W",
                                ) {
                                    self.slide = !self.slide;
                                    self.last_slide = Instant::now();
                                }
                                if item(ui, "Fechar programa", "") {
                                    self.close_program(ctx);
                                }
                                ui.separator();
                                self.view_rotation_menu(ui);
                                ui.add_enabled_ui(!self.files.is_empty(), |ui| {
                                    if item(ui, "Ir para imagem", "") {
                                        self.dialog = Some(Dialog::GoTo(String::new(), true));
                                    }
                                });
                                return;
                            }
                            ui.menu_button(t("Recortar"), |ui| {
                                self.crop_choices(ui, false);
                            });
                            if self.jpeg.is_some() {
                                ui.add_enabled_ui(!self.dirty, |ui| {
                                    ui.menu_button(t("Recorte JPEG"), |ui| {
                                        self.crop_choices(ui, true);
                                    });
                                });
                            }
                            if !editing
                                && !self.busy
                                && self.selection.is_some()
                                && item(ui, "Inverter proporção", "")
                            {
                                self.invert_crop_ratio();
                            }
                            if item(ui, "Aplicar recorte", "Enter / Ctrl+Y") {
                                self.apply_crop(ctx);
                            }
                            if item(ui, "Copiar", "Ctrl+C") {
                                self.clipboard_copy();
                            }
                            ui.separator();
                            self.view_rotation_menu(ui);
                            ui.add_enabled_ui(!self.files.is_empty(), |ui| {
                                if item(ui, "Ir para imagem", "") {
                                    self.dialog = Some(Dialog::GoTo(String::new(), true));
                                }
                            });
                        });
                    }
                } else if !self.busy
                    && self.loading.is_none()
                    && self.error.is_none()
                    && self.dialog.is_none()
                {
                    egui::Area::new(egui::Id::new("welcome"))
                        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                        .show(ctx, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new("LumeView").size(32.0).color(Color32::WHITE));
                                ui.label(
                                    egui::RichText::new(t(
                                        "Abra uma imagem ou cole da área de transferência.",
                                    ))
                                    .color(Color32::LIGHT_GRAY),
                                );
                                ui.add_space(16.0);
                                ui.horizontal(|ui| {
                                    if ui.button(t("Abrir imagem")).clicked() {
                                        self.choose_open();
                                    }
                                    if ui.button(t("Colar como nova imagem")).clicked() {
                                        self.clipboard_paste(ctx);
                                    }
                                });
                                ui.add_space(12.0);
                                let hint = if self.file_drop {
                                    "Arraste um arquivo para a janela • Ctrl+O abrir • Ctrl+V colar"
                                } else {
                                    "Ctrl+O abrir • Ctrl+V colar"
                                };
                                ui.label(egui::RichText::new(t(hint)).small().color(Color32::GRAY));
                            });
                        });
                }
                if self.fullscreen && self.settings.show_art_title {
                    let title = self.display_name();
                    let [r, g, b] = self.settings.title_color;
                    let color = Color32::from_rgb(r, g, b);
                    let horizontal = match self.settings.title_alignment {
                        1 => egui::Align::Center,
                        2 => egui::Align::Max,
                        _ => egui::Align::Min,
                    };
                    let vertical = match self.settings.title_position {
                        1 => egui::Align::Center,
                        2 => egui::Align::Max,
                        _ => egui::Align::Min,
                    };
                    let anchor = egui::Align2([horizontal, vertical]);
                    let pos = anchor.pos_in_rect(&rect.shrink(12.0));
                    let font = egui::FontId::proportional(self.settings.title_size.clamp(10.0, 36.0));
                    let galley = ui.painter().layout_no_wrap(title, font, color);
                    let bounds = anchor.anchor_rect(Rect::from_min_size(pos, galley.size()));
                    let alpha = ((100 - self.settings.title_background_transparency.min(100)) as f32 * 2.55)
                        .round() as u8;
                    ui.painter().rect_filled(
                        bounds.expand2(Vec2::new(5.0, 3.0)),
                        2.0,
                        Color32::from_black_alpha(alpha),
                    );
                    ui.painter().galley(bounds.min, galley, color);
                }
                if let Some((label, started)) = &self.zoom_notice {
                    if started.elapsed() < Duration::from_secs(3) {
                        egui::Area::new(egui::Id::new("zoom_notice"))
                            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 70.0))
                            .interactable(false)
                            .order(egui::Order::Foreground)
                            .show(ctx, |ui| {
                                egui::Frame::NONE
                                    .fill(Color32::from_black_alpha(220))
                                    .corner_radius(6.0)
                                    .inner_margin(14.0)
                                    .show(ui, |ui| {
                                        let galley = ui.painter().layout_no_wrap(
                                            t(label),
                                            egui::FontId::proportional(24.0),
                                            Color32::WHITE,
                                        );
                                        let (_, bounds) = ui.allocate_space(galley.size());
                                        ui.painter().galley(bounds.min, galley.clone(), Color32::WHITE);
                                        ui.painter().galley(
                                            bounds.min + Vec2::new(0.5, 0.0),
                                            galley,
                                            Color32::WHITE,
                                        );
                                    });
                            });
                        ctx.request_repaint_after(
                            Duration::from_secs(3) - started.elapsed().min(Duration::from_secs(3)),
                        );
                    }
                }
                if self.busy
                    || self
                        .loading
                        .as_ref()
                        .map(|(_, t)| t.elapsed() > Duration::from_millis(250))
                        .unwrap_or(false)
                {
                    let text = self
                        .batch_progress
                        .map(|(n, t)| format!("Convertendo {n}/{t}"))
                        .unwrap_or_else(|| "Processando".into());
                    ui.painter().text(
                        rect.left_bottom() + Vec2::new(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        i18n::t(&text),
                        egui::FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                } else if let Some((s, t)) = &self.notice {
                    if t.elapsed() < Duration::from_secs(4) {
                        ui.painter().text(
                            rect.left_bottom() + Vec2::new(12.0, -12.0),
                            egui::Align2::LEFT_BOTTOM,
                            i18n::t(s),
                            egui::FontId::proportional(13.0),
                            Color32::LIGHT_GRAY,
                        );
                    }
                }
            });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(e) = self.error.clone() {
            egui::Modal::new(egui::Id::new("error-dialog"))
                .frame(egui::Frame::window(&ctx.style()).inner_margin(16.0).corner_radius(8))
                .show(ctx, |ui| {
                    ui.set_width(480.0);
                    if dialog_header(ui, "Aviso") {
                        self.error = None;
                    }
                    ui.label(t(&e));
                    if ui.button(t("OK")).clicked() {
                        self.error = None;
                    }
                });
            return;
        }
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let title = match &dialog {
            Dialog::Saving { .. } => "Salvando imagem",
            Dialog::Effect(..) => "Efeitos",
            Dialog::GoTo(..) => "Ir para imagem",
            Dialog::Panorama { .. } => "Criar panorama",
            Dialog::Unsaved { .. } => "Alterações não salvas",
            Dialog::FolderEnd { .. } => "Fim da pasta",
            Dialog::Rename(..) => "Renomear arquivo",
            Dialog::ManualRatio { .. } => "Proporção manual",
            Dialog::Resize(..) => "Redimensionar",
            Dialog::Delete { .. } => "Excluir arquivo",
            Dialog::Help => "LumeView · Atalhos",
            Dialog::About => "Sobre o LumeView",
            Dialog::Information => "Informações da imagem",
            Dialog::SaveOriginal(_) => "Salvar no formato original",
            Dialog::SaveAs { .. } => "Salvar imagem",
            Dialog::Dependencies => "Dependências",
            Dialog::Settings => "Preferências",
            Dialog::Search(_) => "Procurar na pasta",
            Dialog::Batch { .. } => "Converter em lote",
        };
        let art_kind = match &dialog {
            Dialog::Delete { .. } => Some((dialog_art::Kind::Delete, 440.0)),
            Dialog::Rename(..) => Some((dialog_art::Kind::Rename, 400.0)),
            Dialog::Settings => Some((dialog_art::Kind::Preferences, 760.0)),
            Dialog::Batch { .. } => Some((dialog_art::Kind::Batch, 620.0)),
            _ => None,
        };
        let artwork = art_kind.map(|(kind, width)| (self.dialog_art.texture(ctx, kind), width));
        let shortcuts_art =
            matches!(dialog, Dialog::Help).then(|| self.dialog_art.texture(ctx, dialog_art::Kind::Shortcuts));
        let information_width = (ctx.screen_rect().width() - 64.0).clamp(120.0, 760.0);
        let information_height = (ctx.screen_rect().height() - 220.0).clamp(80.0, 480.0);
        egui::Window::new(t(title)).title_bar(false).frame(egui::Frame::window(&ctx.style()).inner_margin(16.0).corner_radius(8)).collapsible(false).resizable(matches!(dialog,Dialog::Help|Dialog::Search(_))).anchor(egui::Align2::CENTER_CENTER,Vec2::ZERO).show(ctx,|ui|{
            ui.set_max_width(artwork.as_ref().map(|(_,width)|*width+dialog_art::DISPLAY_SIZE+16.0).unwrap_or(if matches!(dialog,Dialog::Information){information_width}else{650.0}));
            if matches!(dialog,Dialog::Information){ui.set_width(information_width);}
            ui.spacing_mut().item_spacing=Vec2::new(10.0,10.0);
            ui.spacing_mut().button_padding=Vec2::new(14.0,7.0);
            ui.add_space(6.0);
            if let Some((_,width))=&artwork {ui.set_width(*width+dialog_art::DISPLAY_SIZE+16.0);}
            if dialog_header(ui,title) {keep=false;}
            let mut content = |ui: &mut egui::Ui| {
            match &mut dialog {
                Dialog::Saving {close_selected}=>{
                    ui.set_width(440.0);
                    ui.horizontal(|ui|{ui.spinner();ui.label(t("A imagem ainda está sendo salva."));});
                    ui.label(t("Fechar agora pode interromper o salvamento e deixar um arquivo temporário."));
                    let (switch,enter)=ctx.input_mut(|i|(
                        i.consume_key(egui::Modifiers::NONE,Key::Tab)||i.consume_key(egui::Modifiers::SHIFT,Key::Tab)
                        ||i.consume_key(egui::Modifiers::NONE,Key::ArrowLeft)||i.consume_key(egui::Modifiers::NONE,Key::ArrowRight),
                        i.consume_key(egui::Modifiers::NONE,Key::Enter)));
                    if switch {*close_selected = !*close_selected;}
                    ui.horizontal(|ui| {
                        let wait=ui.button(t("Aguardar"));
                        if !*close_selected {wait.request_focus();}
                        if wait.clicked() || (enter && !*close_selected) {self.saves.wait();}
                        let close=ui.button(t("Fechar mesmo assim"));
                        if *close_selected {close.request_focus();}
                        if close.clicked() || (enter && *close_selected) {
                            self.force_close=true;keep=false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    if self.saves.waiting() {ui.small(t("O programa fechará quando o salvamento terminar."));}
                },
                Dialog::GoTo(number,focus) => {
                    ui.set_width(340.0);
                    ui.label(format!("{}: 1–{}",t("Número da imagem"),self.files.len()));
                    let enter=ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,Key::Enter));
                    let response=ui.add(egui::TextEdit::singleline(number).desired_width(140.0));
                    if *focus {response.request_focus();*focus=false;}
                    let destination=number.trim().parse::<usize>().ok().filter(|n|*n>=1 && *n<=self.files.len());
                    if ui.add_enabled(destination.is_some(),egui::Button::new(t("Ir"))).clicked() || (enter && destination.is_some()) {
                        if let Some(destination)=destination {self.navigate(destination as isize-1-self.index as isize);keep=false;}
                    }
                }
                Dialog::Unsaved { action, cancel_selected } => {
                    ui.set_width(440.0);
                    ui.label(t("Esta imagem tem alterações não salvas. Deseja descartá-las?"));
                    let (tab, enter) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::Tab) || i.consume_key(egui::Modifiers::SHIFT, Key::Tab), i.consume_key(egui::Modifiers::NONE, Key::Enter)));
                    if tab { *cancel_selected = !*cancel_selected; }
                    ui.horizontal(|ui| {
                        let discard = ui.button(t("Descartar alterações"));
                        if !*cancel_selected { discard.request_focus(); }
                        if discard.clicked() || (enter && !*cancel_selected) {
                            keep = false;
                            self.dirty = false;
                            if let Some(action) = action.take() {
                                match action {
                                    PendingAction::Open(p) => self.open(p),
                                    PendingAction::Load(p) => {
                                        self.index = self.files.iter().position(|f| f == &p).unwrap_or(self.index);
                                        self.request_load(p);
                                    },
                                    PendingAction::Navigate(delta) => self.navigate(delta),
                                    PendingAction::Paste => self.clipboard_paste(ctx),
                                    PendingAction::Panorama => self.panorama_dialog(),
                                    PendingAction::Delete(permanent) => self.delete(permanent),
                                    PendingAction::Close => self.close_program(ctx),
                                }
                            }
                        }
                        let cancel = ui.button(t("Cancelar"));
                        if *cancel_selected { cancel.request_focus(); }
                        if cancel.clicked() || (enter && *cancel_selected) { keep = false; }
                    });
                },
                Dialog::FolderEnd { selected } => {
                    let (next, previous, enter) = ctx.input_mut(|i| {
                        let next=i.consume_key(egui::Modifiers::NONE,Key::Tab)||i.consume_key(egui::Modifiers::NONE,Key::ArrowRight)||i.consume_key(egui::Modifiers::NONE,Key::ArrowDown);
                        let previous=i.consume_key(egui::Modifiers::SHIFT,Key::Tab)||i.consume_key(egui::Modifiers::NONE,Key::ArrowLeft)||i.consume_key(egui::Modifiers::NONE,Key::ArrowUp);
                        let enter=i.consume_key(egui::Modifiers::NONE,Key::Enter);
                        (next,previous,enter)
                    });
                    if next {*selected=(*selected+1)%3;}
                    if previous {*selected=(*selected+2)%3;}
                    ui.set_width(450.0);
                    ui.label(egui::RichText::new(t("Você chegou à última imagem desta pasta.")).strong().size(17.0));
                    ui.label(t("Deseja voltar à primeira imagem ou abrir outra imagem?"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for (n,label) in ["Reiniciar","Abrir outra imagem","Cancelar"].iter().enumerate() {
                            let button=ui.button(t(label));
                            if *selected==n {button.request_focus();}
                            if button.clicked() || (enter && *selected==n) {
                                keep=false;
                                match n {
                                    0=>{self.index=0;self.request_load(self.files[0].clone());self.last_slide=Instant::now();},
                                    1=>self.choose_open(),
                                    _=>{}
                                }
                            }
                        }
                    });
                    ui.small(t("Tab ou setas: escolher · Enter: confirmar · Esc: cancelar"));
                },
                Dialog::Rename(name,extension,focus)=>{
                    ui.label(t("Novo nome:"));
                    let r=ui.add(egui::TextEdit::singleline(name).desired_width(400.0));
                    if *focus{
                        r.request_focus();let mut state=egui::TextEdit::load_state(ctx,r.id).unwrap_or_default();
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0),egui::text::CCursor::new(name.chars().count()))));
                        state.store(ctx,r.id);*focus=false;
                    }
                    ui.label(t("Extensão:"));
                    ui.add(egui::TextEdit::singleline(extension).desired_width(100.0));
                    ui.small(t("Alterar a extensão não converte o formato da imagem."));
                    if ui.button(t("Renomear")).clicked()||ctx.input(|i|i.key_pressed(Key::Enter)){let extension=extension.trim().trim_start_matches('.');let filename=if extension.is_empty(){name.clone()}else{format!("{name}.{extension}")};self.rename(&filename);keep=false;}
                },
                Dialog::ManualRatio { width, height, lossless } => {
                    ui.set_width(420.0);
                    ui.label(t("Proporção largura : altura"));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(width).desired_width(100.0));
                        if icons::invert_ratio_button(ui).clicked() { std::mem::swap(width, height); }
                        ui.add(egui::TextEdit::singleline(height).desired_width(100.0));
                    });
                    let parsed = width.trim().replace(',', ".").parse::<f32>().ok().zip(height.trim().replace(',', ".").parse::<f32>().ok()).filter(|(w,h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0 && (w/h).is_finite() && w/h > 0.0);
                    let apply = ui.add_enabled(parsed.is_some(),egui::Button::new(t("Aplicar"))).clicked() || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE,Key::Enter));
                    if let Some((w,h)) = parsed.filter(|_| apply) {
                        self.settings.manual_ratio = [w,h];
                        self.begin_crop(Some(w/h), *lossless);
                        keep = false;
                    }
                },
                Dialog::Effect(adjustment) => {
                    ui.set_width(380.0);
                    if adjustment.ui(ui) { self.apply_effect(ctx, adjustment.effect); keep=false; }
                },
                Dialog::Resize(w,h,locked)=>{
                    let (ow,oh)=self.dimensions();
                    let mut width_changed=false; let mut height_changed=false;
                    ui.horizontal(|ui| {
                        ui.label(t("Largura")); width_changed=ui.add(egui::TextEdit::singleline(w).desired_width(90.0)).changed();
                        ui.label(t("Altura")); height_changed=ui.add(egui::TextEdit::singleline(h).desired_width(90.0)).changed();
                    });
                    ui.checkbox(locked,t("Manter proporção"));
                    let parse = |s: &str| s.trim().parse::<u32>().ok().filter(|n| (1..=30000).contains(n));
                    if *locked {
                        if width_changed { if let Some(n)=parse(w) { *h=((n as f64*oh as f64/ow as f64).round().max(1.0) as u32).to_string(); } }
                        else if height_changed { if let Some(n)=parse(h) { *w=((n as f64*ow as f64/oh as f64).round().max(1.0) as u32).to_string(); } }
                    }
                    let dimensions=parse(w).zip(parse(h));
                    if ui.add_enabled(dimensions.is_some(),egui::Button::new(t("Aplicar"))).clicked() {
                        if let Some((w,h))=dimensions { if w as u64*h as u64>100_000_000 { self.fail("Limite desta versão: 100 megapixels."); }
                        else { self.edit(ctx,|im|image::imageops::resize(im,w,h,image::imageops::FilterType::Lanczos3));keep=false; } }
                    }
                },
                Dialog::Delete { permanent, cancel_selected }=>{
                    // Own the two-button keyboard cycle so Tab never escapes this dialog.
                    let (tab, enter)=ctx.input_mut(|i| {
                        let tab=i.consume_key(egui::Modifiers::NONE,Key::Tab)
                            ||i.consume_key(egui::Modifiers::SHIFT,Key::Tab);
                        let enter=i.consume_key(egui::Modifiers::NONE,Key::Enter);
                        (tab,enter)
                    });
                    if tab{*cancel_selected = !*cancel_selected;}
                    ui.set_width(440.0);
                    ui.label(egui::RichText::new(t(if *permanent{"Excluir permanentemente este arquivo?"}else{"Enviar este arquivo à lixeira?"})).size(18.0).strong());
                    if let Some(p)=&self.path{dialog_file(ui,p);}
                    ui.add_space(4.0);
                    ui.separator();
                    ui.horizontal(|ui|{
                        let mut button=egui::Button::new(t(if *permanent{"Excluir permanentemente"}else{"Enviar à lixeira"}));
                        if *permanent{button=button.fill(Color32::from_rgb(150,42,42));}
                        let confirm=ui.add(button);
                        if !*cancel_selected{confirm.request_focus();}
                        if confirm.clicked()||(enter&&!*cancel_selected){self.delete(*permanent);keep=false;}
                        let cancel=ui.button(t("Cancelar"));
                        if *cancel_selected{cancel.request_focus();}
                        if cancel.clicked()||(enter&&*cancel_selected){keep=false;}
                    });
                    ui.small(t("Enter: confirmar opção · Tab: alternar · Esc: cancelar"));
                },
                Dialog::Information=>{
                    ui.set_width(information_width);
                    if ui.button(t("Copiar tudo")).clicked(){
                        let text=self.image_info.iter().map(|(key,value)|format!("{}:\n{}",t(key),information_panel::display_value(key,value))).collect::<Vec<_>>().join("\n\n");
                        match arboard::Clipboard::new().and_then(|mut clipboard|clipboard.set_text(text)){Ok(())=>self.toast(t("Metadados copiados.")),Err(e)=>self.fail(e.to_string())}
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(information_height).auto_shrink([false,true]).show(ui,|ui|{
                        match information_panel::show(ui,&self.image_info,self.busy) {
                            Some(information_panel::Action::Copy(text))=>{match arboard::Clipboard::new().and_then(|mut clipboard|clipboard.set_text(text)){Ok(())=>self.toast(t("Conteúdo de IA copiado.")),Err(e)=>self.fail(e.to_string())}},
                            Some(information_panel::Action::SaveAiWebp)=>self.export_ai_webp(),
                            None=>{},
                        }

                    });
                },
                Dialog::SaveAs {format,quality,preserve_metadata}=>{
                    ui.set_width(430.0);
                    ui.label(t("Formato"));
                    ui.horizontal(|ui| {
                        ui.radio_value(format,Format::Jpeg,"JPG");
                        ui.radio_value(format,Format::Png,"PNG");
                        ui.radio_value(format,Format::Webp,"WebP");
                        ui.radio_value(format,Format::Jxl,"JPEG XL");
                    });
                    if *format != Format::Png {
                        egui::ComboBox::from_label(t("Qualidade"))
                            .selected_text(save_dialog::quality_label(*quality))
                            .show_ui(ui, |ui| {
                                for preset in save_dialog::QUALITY_PRESETS {
                                    ui.selectable_value(quality, preset, save_dialog::quality_label(preset));
                                }
                            });
                    }
                    ui.separator();
                    if self.path.is_some() || self.book.is_some() {
                        ui.checkbox(preserve_metadata,t("Preservar metadados"));
                    }
                    if ui.button(t("Salvar")).clicked() {
                        let quality = (*format != Format::Png).then_some(*quality);
                        if self.export_dialog_with_metadata(*format, *preserve_metadata, quality) {
                            self.settings.remember_save(*format, quality);
                        }
                        keep = false;
                    }
                    if let Some(path)=self.path.clone() {
                        if ui.button(t("Salvar no formato original")).clicked(){self.dialog=Some(Dialog::SaveOriginal(path));keep=false;}
                    }
                },
                Dialog::SaveOriginal(path)=>{
                    ui.set_width(440.0);ui.label(t("Substituir o arquivo atual pelas alterações?"));dialog_file(ui,path);
                    ui.small(t("O formato real será mantido. Formatos com perdas serão recomprimidos e os metadados serão removidos."));
                    if ui.button(t("Salvar")).clicked(){
                        if let Some(pixels)=self.image.clone(){let path=path.clone();let tx=self.tx.clone();let ctx=ctx.clone();let quality=match path.extension().and_then(|ext|ext.to_str()).map(str::to_ascii_lowercase).as_deref(){
                                Some("webp")=>self.settings.webp_quality,
                                Some("jxl")=>self.settings.jxl_quality,
                                _=>self.settings.jpeg_quality,
                            };self.busy=true;self.saves.begin();
                            std::thread::spawn(move||{let result=image_details::save_original(&pixels,&path,quality);let _=tx.send(Message::Saved(path,result));ctx.request_repaint();});}
                        keep=false;
                    }
                },
                Dialog::Settings=>{
                    ui.set_min_width(760.0);ui.set_max_width(760.0);
                    ui.horizontal_top(|ui| {
                        ui.set_max_height(400.0);
                        ui.allocate_ui_with_layout(Vec2::new(170.0,400.0),egui::Layout::top_down(egui::Align::Min),|ui|{
                            for (page, label) in [
                                (SettingsPage::Appearance, "Aparência"),
                                (SettingsPage::Toolbar, "Barra de ferramentas"),
                                (SettingsPage::Viewing, "Visualização"),
                                (SettingsPage::Fullscreen, "Tela cheia / Apresentação"),
                                (SettingsPage::Export, "Exportação"),
                                (SettingsPage::Language, "Idioma"),
                                (SettingsPage::Shortcuts, "Atalhos"),
                            ] {
                                ui.selectable_value(&mut self.settings_page, page, t(label));
                            }
                        });
                        ui.add_sized([1.0,400.0],egui::Separator::default().vertical());
                        ui.allocate_ui_with_layout(Vec2::new(560.0,400.0),egui::Layout::top_down(egui::Align::Min),|ui|{
                            egui::ScrollArea::vertical().max_height(400.0).show(ui,|ui|{
                                match self.settings_page {
                                    SettingsPage::Appearance => {
                                        ui.heading(t("Aparência"));ui.separator();
                                        ui.checkbox(&mut self.settings.checkerboard,t("Fundo quadriculado para transparência"));
                                        ui.label(t("Transparência dos menus"));
                                        ui.add(egui::Slider::new(&mut self.settings.menu_transparency,0..=100).suffix("%"));
                                        ui.label(t("Tema"));
                                        for (theme,name) in [(Theme::Dark,"Escuro"),(Theme::Light,"Claro"),(Theme::Neon,"Neon + preto"),(Theme::System,"Sistema")]{if ui.radio_value(&mut self.settings.theme,theme,t(name)).clicked() && theme==Theme::Neon {self.settings.screen_color=[0,0,0];}}
                                        if self.settings.theme==Theme::Neon {ui.horizontal(|ui| {ui.label(t("Cor neon"));preferences::color_button(ui,&t("Escolher"),&mut self.settings.neon_color);});}
                                    }
                                    SettingsPage::Toolbar => {
                                        ui.heading(t("Barra de ferramentas"));
                                        ui.separator();
                                        let buttons = &mut self.settings.toolbar_buttons;
                                        ui.checkbox(&mut buttons.open, t("Abrir"));
                                        ui.checkbox(&mut buttons.save, t("Salvar"));
                                        ui.checkbox(&mut buttons.previous, t("Anterior"));
                                        ui.checkbox(&mut buttons.next, t("Próxima"));
                                        ui.checkbox(&mut buttons.zoom_out, t("Reduzir"));
                                        ui.checkbox(&mut buttons.zoom_in, t("Ampliar"));
                                        ui.checkbox(&mut buttons.recycle, t("Enviar à lixeira"));
                                        ui.checkbox(&mut buttons.information, t("Informações da imagem"));
                                    }
                                    SettingsPage::Viewing => {
                                        ui.heading(t("Visualização"));ui.separator();
                                        ui.checkbox(&mut self.settings.auto_restart,t("Reiniciar automaticamente ao chegar ao fim da pasta"));
                                        let mut top_left=self.settings.zoom_top_left;
                                        if ui.checkbox(&mut top_left,t("Iniciar zoom no canto superior esquerdo (C)")).changed() {self.toggle_zoom_alignment();}
                                        ui.separator();ui.label(t("Modo inicial"));
                                        for (label,fit) in FITS {ui.radio_value(&mut self.settings.fit,fit,t(label));}
                                    }
                                    SettingsPage::Fullscreen => {
                                        ui.heading(t("Tela cheia / Apresentação"));ui.separator();ui.label(t("Modo de zoom (1–7)"));
                                        for (label,fit) in FITS {if ui.radio(self.wheel_fit==fit,t(label)).clicked(){self.set_fit(fit);}}
                                        ui.separator();
                                        ui.horizontal(|ui|{ui.label(t("Cor da tela"));preferences::color_button(ui,&t("Escolher"),&mut self.settings.screen_color);});
                                        ui.horizontal(|ui|{ui.label(t("Cor do título em tela cheia"));preferences::color_button(ui,&t("Escolher"),&mut self.settings.title_color);});
                                        ui.horizontal(|ui|{ui.label(t("Transparência do fundo do texto"));ui.add(egui::DragValue::new(&mut self.settings.title_background_transparency).range(0..=100).suffix("%"));});
                                        ui.horizontal(|ui|{ui.label(t("Tamanho do texto"));ui.add(egui::DragValue::new(&mut self.settings.title_size).range(10.0..=36.0).suffix(" px"));});
                                        ui.horizontal(|ui|{ui.label(t("Posição do texto"));for (i,name) in ["Topo","Meio","Embaixo"].iter().enumerate(){ui.radio_value(&mut self.settings.title_position,i as u8,t(name));}});
                                        ui.horizontal(|ui|{ui.label(t("Alinhamento do texto"));for (i,name) in ["Esquerda","Centro","Direita"].iter().enumerate(){ui.radio_value(&mut self.settings.title_alignment,i as u8,t(name));}});
                                        ui.checkbox(&mut self.settings.show_art_title,t("Mostrar título da arte (T, somente em tela cheia)"));
                                        ui.checkbox(&mut self.hide_cursor,t("Ocultar cursor em tela cheia (F11)"));
                                        ui.horizontal(|ui|{ui.label(t("Intervalo da apresentação"));ui.add(egui::DragValue::new(&mut self.settings.slide_seconds).range(1.0..=30.0).speed(0.5));ui.label(t("segundos"));});
                                    }
                                    SettingsPage::Export => {
                                        ui.heading(t("Qualidade de exportação"));ui.separator();
                                        ui.label("JPEG");ui.add(egui::Slider::new(&mut self.settings.jpeg_quality,1..=100).suffix("%"));
                                        ui.label("WebP");ui.add(egui::Slider::new(&mut self.settings.webp_quality,1..=100).suffix("%"));
                                        ui.label("JPEG XL");ui.add(egui::Slider::new(&mut self.settings.jxl_quality,1..=100).suffix("%"));
                                    }
                                    SettingsPage::Shortcuts => {
                                        ui.heading(t("Atalhos personalizáveis"));ui.separator();
                                        ui.label(t("Digite a tecla ou combinação, por exemplo Alt+K ou Ctrl+Shift+R."));
                                        ui.small(t("Navegação, área de transferência, Esc e Enter mantêm os atalhos padrão."));
                                        for (action,default) in keymap::ACTIONS {
                                            ui.horizontal(|ui| {
                                                ui.add_sized([255.0,24.0],egui::Label::new(t(action)));
                                                let value=self.settings.shortcuts.entry((*default).into()).or_insert_with(||(*default).into());
                                                ui.add(egui::TextEdit::singleline(value).desired_width(150.0));
                                            });
                                        }
                                        if !keymap::validation(&self.settings.shortcuts) {ui.colored_label(Color32::RED,t("Atalho inválido, reservado ou repetido. Os padrões serão usados até corrigir."));}
                                        if ui.button(t("Restaurar atalhos padrão")).clicked() {self.settings.shortcuts.clear();}
                                    }
                                    SettingsPage::Language => {
                                        ui.heading(t("Idioma"));ui.separator();
                                        ui.radio_value(&mut self.settings.language,Language::English,"English");
                                        ui.radio_value(&mut self.settings.language,Language::Spanish,"Español");
                                        ui.radio_value(&mut self.settings.language,Language::French,"Français");
                                        ui.radio_value(&mut self.settings.language,Language::Italian,"Italiano");
                                        ui.radio_value(&mut self.settings.language,Language::Portuguese,"Português");
                                    }
                                }
                            });
                        });
                    });
                    ui.separator();ui.small(t("Preferências são salvas ao fechar o aplicativo."));
                },
                Dialog::Dependencies=>{
                    ui.label(t("JPEG/WebP são abertos diretamente. ImageMagick atende formatos adicionais e exportação sob demanda. jpegtran realiza recorte e rotação JPEG sem recompressão."));
                    ui.label(format!("magick: {}",backend::tool("magick").display()));
                    ui.label(format!("jpegtran: {}",backend::tool("jpegtran").display()));
                    ui.label(t("Linux: instale ImageMagick 7 com suporte AVIF/WebP e libjpeg-turbo. Variáveis LUMEVIEW_MAGICK e LUMEVIEW_JPEGTRAN permitem indicar os executáveis."));
                },
                Dialog::About=>{
 ui.horizontal(|ui|{ui.image((self.logo.id(),Vec2::splat(96.0)));ui.vertical(|ui|{
 ui.heading("LumeView");
 ui.horizontal(|ui| {
     ui.label(format!("{} · {} bits",env!("CARGO_PKG_VERSION"),usize::BITS));
     ui.hyperlink_to("GitHub","https://github.com/flavw/LumeView");
 });
 ui.label(t("Um visualizador de imagens simples e rápido."));
 ui.label(t("Este gatinho se chama Lume."));
 ui.label(t("Criado por flavw · CC0 1.0"));
 });});ui.add_space(8.0);
 if ui.button(t("Dependências")).clicked(){self.dialog=Some(Dialog::Dependencies);keep=false;}
 }
                Dialog::Help=>{
                    ui.set_width(650.0);
                    egui::ScrollArea::vertical().max_height(500.0).show(ui,|ui|{
                        ui.label(format!("LumeView {}",env!("CARGO_PKG_VERSION")));ui.separator();
                        let mut art_bounds=None;
                        for(k,v)in [
                            ("← / →","Imagem anterior / próxima; com seleção, mover recorte"),("↑ / ↓","Mover imagem verticalmente; com seleção, mover recorte"),
                            ("Espaço / Backspace","Próxima / anterior"),("Page Down / Page Up","Rolar para baixo / cima; novo pressionamento no limite muda a imagem"),("Ctrl + navegação","Pular 5 imagens"),
                            ("Ctrl + 0–9","Avançar N (0 = 10); Shift inverte"),("Ctrl+Home / Ctrl+End","Primeira / última imagem"),
                            ("+ ou = / −","Ampliar / reduzir"),("1–7","Modos de ajuste, conforme menu Exibir"),("Enter / F","Tela cheia / janela"),("Duplo clique esquerdo","Tela cheia / janela"),("T","Mostrar / ocultar título da arte (tela cheia)"),
                            ("Esc","Cancelar seleção, sair da tela cheia ou fechar"),("F2 / F6","Renomear, incluindo extensão"),("F5","Recarregar imagem e pasta"),
                            ("F7 / F8","Mover / copiar arquivo"),("Del / Shift+Del","Lixeira / exclusão permanente, com confirmação"),("F11","Ocultar / mostrar cursor em tela cheia"),
                            ("B / H / J / S / I","Pintura: pincel / mão / correção localizada / carimbo / conta-gotas"),
                            ("M ou V / C / G / T","Pintura: selecionar e mover / recortar / balde de tinta / texto"),
                            ("U / Shift+U","Pintura: última forma / alternar entre formas"),
                            ("Shift+J","Pintura: alternar correção localizada / remover"),
                            ("R","Girar exibição 90° à direita"),("L","Girar exibição 90° à esquerda"),("F12","Painel de pintura"),("I","Informações da imagem"),("P","Preferências"),("C","Alternar zoom entre centro e canto superior esquerdo"),("E","Exportar JPEG"),("W","Exportar WebP"),("Q","Exportar PNG"),("X","Exportar JPEG XL"),("Ctrl+P","Imprimir"),("Ctrl+O","Abrir imagem"),("Ctrl+S","Salvar imagem"),("Ctrl+A","Selecionar / desselecionar tudo"),
                            ("Enter / Ctrl+Y","Aplicar recorte selecionado"),("Ctrl+Shift+L","Iniciar recorte JPEG sem perdas"),("Ctrl + setas","Redimensionar seleção proporcionalmente"),
                            ("Shift + setas","Mover seleção em passos maiores"),("Alt + setas","Alterar largura / altura da seleção"),
                            ("Ctrl+Z / Ctrl+J","Desfazer / refazer edições"),("Ctrl+C / Ctrl+Insert","Copiar imagem ou seleção"),("Ctrl+V","Colar como nova imagem"),
                            ("Alt + arrastar botão direito","Ajustar tamanho: pincel, carimbo e correção localizada; dureza: somente pincel"),
                            ("Ctrl+H","Tamanho original"),("Ctrl+G","Escala de cinza"),("Ctrl+R","Redimensionar"),("Ctrl+F","Procurar na pasta"),
                            ("Ctrl+M","Imagem aleatória"),("Ctrl+N","Abrir em outra janela"),("Ctrl+W","Iniciar / parar apresentação"),
                            ("F9","Pausar / continuar apresentação"),
                            ("Pause (Windows)","Pausar apresentação; outra tecla continua"),
                        ].into_iter().filter(|(k,_)|cfg!(windows)||*k!="Pause (Windows)"){
                            ui.horizontal_wrapped(|ui|{icons::shortcut(ui,&keymap::current_label(&t(k)));ui.label(t(v));});
                            if k=="Page Down / Page Up" {
                                art_bounds=Some(Rect::from_min_size(
                                    Pos2::new(ui.max_rect().right()-dialog_art::DISPLAY_SIZE,ui.cursor().top()),
                                    Vec2::splat(dialog_art::DISPLAY_SIZE)));
                            }
                        }
                        ui.separator();ui.label(t("Edições comuns ficam em memória até exportar. Navegar descarta essas edições. Recorte JPEG sem perdas salva uma cópia com sufixo _crop, _crop1, _crop2, preservando o original. JPEG com orientação EXIF diferente de 1 usa recorte comum nesta versão."));
                        ui.label(t("Imagens animadas e multipáginas: apenas o primeiro quadro. Sem OCR, miniaturas, impressão, captura de tela, filtros 8BF ou edição IPTC nesta versão."));
                        if let (Some(texture),Some(bounds))=(&shortcuts_art,art_bounds) {
                            // Overlay within the scrolling content; do not push shortcut rows down.
                            ui.painter().image(texture.id(),bounds,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.0,1.0)),Color32::WHITE);
                        }
                    });
                },
                Dialog::Search(query)=>{
                    ui.set_width(480.0);ui.add(egui::TextEdit::singleline(query).desired_width(f32::INFINITY).hint_text(t("Parte do nome do arquivo")));
                    let q=query.to_lowercase();let matches:Vec<_>=self.files.iter().enumerate().filter(|(_,p)|p.file_name().unwrap_or_default().to_string_lossy().to_lowercase().contains(&q)).map(|(n,p)|(n,p.file_name().unwrap_or_default().to_string_lossy().into_owned())).collect();
                    egui::ScrollArea::vertical().max_height(360.0).show(ui,|ui|{for(n,name)in matches{if ui.add_sized([ui.available_width(),30.0],egui::Button::new(name)).clicked(){self.navigate(n as isize-self.index as isize);keep=false;}}});
                },
                Dialog::Panorama { files, vertical, gap, color } => {
                    ui.set_width(520.0);
                    if ui.button(t("Adicionar imagens")).clicked() {
                        if let Some(selected) = parent_window::file_dialog()
                            .add_filter(t("Imagens"), &["jpg","jpeg","png","webp","avif","gif","bmp","tif","tiff","heic","ico","svg","svgz"])
                            .pick_files() { files.extend(selected.into_iter().map(panorama::Input::File)); }
                    }
                    if ui.add_enabled(self.image.is_some(), egui::Button::new(t("Adicionar imagem aberta"))).clicked() {
                        if let Some(pixels) = &self.image {
                            files.push(panorama::Input::Opened { pixels: pixels.clone(), name: self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t("Documento em memória")) });
                        }
                    }
                    ui.label(t("A ordem abaixo define a sequência das imagens."));
                    let mut change = None;
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for (index,path) in files.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if icons::tool_button(ui,"Mover para cima",index > 0) { change = Some((index,0)); }
                                if icons::tool_button(ui,"Mover para baixo",index + 1 < files.len()) { change = Some((index,1)); }
                                if icons::tool_button(ui,"Remover da lista",true) { change = Some((index,2)); }
                                ui.label(path.name()).on_hover_text(path.description());
                            });
                        }
                    });
                    if let Some((index,action)) = change { match action { 0 => files.swap(index,index-1), 1 => files.swap(index,index+1), _ => { files.remove(index); } } }
                    ui.separator();
                    ui.horizontal(|ui| { ui.radio_value(vertical,false,t("Horizontal")); ui.radio_value(vertical,true,t("Vertical")); });
                    ui.horizontal(|ui| { ui.label(t("Espaçamento (px)")); ui.add(egui::TextEdit::singleline(gap).desired_width(90.0)); });
                    preferences::color_button(ui,&t("Cor do espaçamento e fundo"),color);
                    ui.label(t("Mantém o tamanho original e centraliza imagens de tamanhos diferentes."));
                    ui.label(t("O panorama abre como nova imagem. Use Salvar para gravar."));
                    let parsed_gap=gap.trim().parse::<u32>().ok().filter(|n| *n <= 10000);
                    if ui.add_enabled(files.len() >= 2 && parsed_gap.is_some(),egui::Button::new(t("Criar panorama"))).clicked() {
                        let (files,vertical,gap,color) = (files.clone(),*vertical,parsed_gap.unwrap(),*color);
                        self.busy = true;
                        let tx = self.tx.clone();
                        std::thread::spawn(move || { let _ = tx.send(Message::Panorama(panorama::create(&files,vertical,gap,color))); });
                        keep = false;
                    }
                },
                Dialog::Batch{files,dest,format,quality,resize,width,height,proportional,percentage,percent,rename,name,digits,start,convert,preserve_ai}=>{
                    ui.set_width(620.0);
                    egui::ScrollArea::vertical().max_height(500.0).show(ui,|ui| {
                    ui.label(format!("{} {}",files.len(),t("imagens selecionadas")));
                    if ui.button(t("Selecionar imagens")).clicked(){if let Some(f)=parent_window::file_dialog().pick_files(){*files=f;}}
                    if ui.button(t("Usar imagens da pasta atual")).clicked(){*files=self.files.clone();}
                    ui.label(format!("{}: {}",t("Destino"),dest.display()));
                    if ui.button(t("Escolher pasta de saída")).clicked(){if let Some(p)=parent_window::file_dialog().pick_folder(){*dest=p;}}
                    ui.checkbox(convert,t("Converter imagens"));
                    if *convert {
                        ui.horizontal(|ui|{ui.radio_value(format,Format::Jpeg,"JPEG");ui.radio_value(format,Format::Webp,"WebP");ui.radio_value(format,Format::Png,"PNG");ui.radio_value(format,Format::Jxl,"JPEG XL");});
                    }
                    ui.add(egui::Slider::new(quality,1..=100).text(t("Qualidade")));
                    ui.add_enabled(*convert && matches!(*format,Format::Webp|Format::Jxl),egui::Checkbox::new(preserve_ai,t("Preservar parâmetros de IA (EXIF)")));
                    ui.checkbox(resize,t("Redimensionar em lote"));
                        if *resize {
                            ui.horizontal(|ui| {ui.radio_value(percentage,false,t("Pixels"));ui.radio_value(percentage,true,t("Porcentagem"));});
                            if *percentage {ui.horizontal(|ui|{ui.label("%");ui.add(egui::TextEdit::singleline(percent).desired_width(80.0));});ui.small(t("50% reduz largura e altura pela metade."));}
                            else {
                                ui.horizontal(|ui| {ui.label(t("Largura"));ui.add(egui::TextEdit::singleline(width).desired_width(80.0));ui.label(t("Altura"));ui.add(egui::TextEdit::singleline(height).desired_width(80.0));});
                                ui.checkbox(proportional,t("Manter proporção"));
                                ui.small(t("Com proporção mantida, as dimensões são os limites da imagem final."));
                            }
                        }
                    if !*convert && *resize {ui.small(t("Mantém o formato original e salva cópias na pasta de saída."));}
                    ui.separator();ui.checkbox(rename,t("Renomear em lote"));
                    if *rename {
                        ui.horizontal(|ui|{ui.label(t("Nome base"));ui.add(egui::TextEdit::singleline(name).desired_width(200.0));});
                        ui.horizontal(|ui|{ui.label(t("Número de dígitos"));ui.add(egui::TextEdit::singleline(digits).desired_width(55.0));ui.label(t("Número inicial"));ui.add(egui::TextEdit::singleline(start).desired_width(100.0));});
                        ui.small(t(if *convert || *resize {"A numeração será aplicada aos arquivos exportados; originais preservados."} else {"Sem conversão, renomeia os arquivos originais na própria pasta e mantém a extensão."}));
                    }
                    let dimensions=width.trim().parse::<u32>().ok().zip(height.trim().parse::<u32>().ok()).filter(|(w,h)|*w>0 && *h>0 && *w<=30000 && *h<=30000 && u64::from(*w)*u64::from(*h)<=100_000_000);
                    let scale=percent.trim().replace(',',".").parse::<f64>().ok().filter(|p|p.is_finite() && *p>0.0 && *p<=1000.0);
                    let resize_option=if *percentage {scale.map(batch::Resize::Percent)}else{dimensions.map(|(w,h)|batch::Resize::Pixels(w,h,*proportional))};
                    let naming=digits.trim().parse::<usize>().ok().zip(start.trim().parse::<u64>().ok()).map(|(digits,start)|batch::Naming{base:name.clone(),digits,start}).filter(|n|n.filename(files.len().saturating_sub(1),format.ext()).is_ok());
                    if let Some(naming)=naming.as_ref().filter(|_|*rename) {
                        let extension=if *convert {format.ext().to_owned()}else{files.first().and_then(|p|p.extension()).map(|e|e.to_string_lossy().into_owned()).unwrap_or_else(||"jpg".into())};
                        ui.label(naming.filename(0,&extension).unwrap_or_default());
                    }
                    let valid=!files.is_empty() && (*convert || *resize || *rename) && (!(*convert || *resize) || dest.is_dir()) && (!*rename || naming.is_some()) && (!*resize || resize_option.is_some());
                    if ui.add_enabled(valid,egui::Button::new(t("Executar lote"))).clicked(){self.start_batch(files.clone(),dest.clone(),*format,*quality,if *resize {resize_option}else{None},if *rename {naming}else{None},*convert,*preserve_ai);keep=false;}
                    });

                },
            }
            };
            if let Some((texture,width))=&artwork {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x=16.0;
                    ui.vertical(|ui| {ui.set_width(*width);content(ui);});
                    ui.add(egui::Image::new((texture.id(),Vec2::splat(dialog_art::DISPLAY_SIZE))).sense(Sense::hover()));
                });
            } else {content(ui);}
            if !matches!(dialog,Dialog::Saving { .. }|Dialog::Delete { .. }|Dialog::FolderEnd { .. }|Dialog::Unsaved { .. }){
                ui.add_space(4.0);ui.separator();
                let label=if matches!(dialog,Dialog::Effect(..)|Dialog::Rename(..)|Dialog::Resize(..)|Dialog::ManualRatio{..}|Dialog::SaveOriginal(_)|Dialog::SaveAs{..}|Dialog::Batch{..}){"Cancelar"}else{"Fechar"};
                if ui.button(t(label)).clicked(){keep=false;}
            }
            ui.add_space(4.0);
        });
        if keep {
            self.dialog = Some(dialog);
        } else if matches!(dialog, Dialog::Saving { .. }) {
            self.saves.cancel_wait();
        }
    }
}

fn dialog_header(ui: &mut egui::Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(t(title)).strong().size(18.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, response) = ui.allocate_exact_size(
                Vec2::splat(24.0),
                Sense::click().difference(Sense::focusable_noninteractive()),
            );
            let color = if response.hovered() { Color32::WHITE } else { ui.visuals().text_color() };
            if response.hovered() {
                ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(175, 55, 65));
            }
            let d = Vec2::splat(5.0);
            ui.painter().line_segment([rect.center() - d, rect.center() + d], Stroke::new(1.5_f32, color));
            ui.painter().line_segment(
                [rect.center() + Vec2::new(-5.0, 5.0), rect.center() + Vec2::new(5.0, -5.0)],
                Stroke::new(1.5_f32, color),
            );
            close = response.clicked_by(egui::PointerButton::Primary);
            response.on_hover_text(t("Fechar"));
        });
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    close
}

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
fn tool_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    icons::tool_button(ui, label, enabled)
}

fn dialog_file(ui: &mut egui::Ui, path: &std::path::Path) {
    egui::Frame::group(ui.style()).inner_margin(12.0).show(ui, |ui| {
        ui.set_width((ui.available_width() - 24.0).max(120.0));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ui.add(egui::Label::new(egui::RichText::new(name).strong()).wrap());
        if let Some(parent) = path.parent() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(parent.display().to_string())
                        .small()
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
        }
    });
}

fn key_number(k: Key) -> Option<usize> {
    match k {
        Key::Num0 => Some(0),
        Key::Num1 => Some(1),
        Key::Num2 => Some(2),
        Key::Num3 => Some(3),
        Key::Num4 => Some(4),
        Key::Num5 => Some(5),
        Key::Num6 => Some(6),
        Key::Num7 => Some(7),
        Key::Num8 => Some(8),
        Key::Num9 => Some(9),
        _ => None,
    }
}
fn item(ui: &mut egui::Ui, label: &str, shortcut: &str) -> bool {
    let clicked =
        ui.add(egui::Button::new(t(label)).shortcut_text(keymap::current_label(shortcut))).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        keymap::set_current(&self.settings.shortcuts);
        #[cfg(windows)]
        {
            let down = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x13) } < 0;
            if down && !self.pause_down && self.slide && ctx.input(|i| i.viewport().focused.unwrap_or(false))
            {
                self.paused = !self.paused;
                self.last_slide = Instant::now();
            }
            self.pause_down = down;
        }
        i18n::set_language(self.settings.language);
        match self.settings.theme {
            Theme::Dark | Theme::Neon => ctx.set_theme(egui::ThemePreference::Dark),
            Theme::Light => ctx.set_theme(egui::ThemePreference::Light),
            Theme::System => ctx.set_theme(egui::ThemePreference::System),
        }
        let mut visuals =
            if ctx.theme() == egui::Theme::Light { egui::Visuals::light() } else { egui::Visuals::dark() };
        if self.settings.theme == Theme::Neon {
            let [r, g, b] = self.settings.neon_color;
            let neon = Color32::from_rgb(r, g, b);
            visuals.panel_fill = Color32::BLACK;
            visuals.window_fill = Color32::BLACK;
            visuals.extreme_bg_color = Color32::BLACK;
            visuals.window_stroke = Stroke::new(1.0_f32, neon);
            visuals.widgets.hovered.fg_stroke.color = neon;
            visuals.widgets.active.fg_stroke.color = neon;
            visuals.selection.bg_fill = neon.gamma_multiply(0.4);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
            visuals.hyperlink_color = neon;
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(12, 20, 18);
            visuals.widgets.hovered.bg_fill = neon.gamma_multiply(0.25);
            visuals.widgets.active.bg_fill = neon.gamma_multiply(0.4);
        }
        ctx.set_visuals(visuals);
        if ctx.input(|i| i.viewport().close_requested())
            && !self.force_close
            && (self.saves.active() || self.dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.saves.active() || !matches!(self.dialog, Some(Dialog::Unsaved { .. })) {
                self.close_program(ctx);
            }
        }
        self.pixel_ratio = ctx.pixels_per_point();
        self.messages(ctx);
        if self.editor.text.is_some() {
            let typing = ctx.wants_keyboard_input();
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                    self.editor.text.as_mut().unwrap().action = Some(false);
                } else if i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                    || (!typing && i.consume_key(egui::Modifiers::NONE, Key::Enter))
                {
                    self.editor.text.as_mut().unwrap().action = Some(true);
                }
            });
        } else if self.editor.floating.is_some() {
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                    self.editor.selection_action = Some(false);
                } else if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                    self.editor.selection_action = Some(true);
                }
            });
        } else if self.editor.tool == paint::Tool::Select
            && self.editor.start.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.editor.reset_gesture();
        } else if self.editor.start.is_none() {
            self.shortcuts(ctx);
        }
        if !self.fullscreen {
            self.fullscreen_chrome_last = None;
            self.fullscreen_chrome_opacity = 0.0;
            ctx.animate_bool_with_time(egui::Id::new("fullscreen_chrome_fade"), false, 0.0);
            self.menus(ctx);
            self.toolbar(ctx);
            self.status_bar(ctx);
        } else {
            let now = Instant::now();
            let pointer = ctx.input(|i| i.pointer.hover_pos());
            let corner = pointer.is_some_and(|p| p.x <= 32.0 && p.y <= 32.0 && p.x >= 0.0 && p.y >= 0.0);
            let on_controls = self.fullscreen_chrome_opacity > 0.05
                && pointer.is_some_and(|p| self.chrome_rect.expand(6.0).contains(p));
            let popup = ctx.memory(|m| m.any_popup_open());
            if corner || on_controls || (popup && self.fullscreen_chrome_last.is_some()) {
                self.fullscreen_chrome_last = Some(now);
            }
            let visible = self
                .fullscreen_chrome_last
                .is_some_and(|last| now.duration_since(last) < Duration::from_secs(3));
            self.fullscreen_chrome_opacity =
                ctx.animate_bool_with_time(egui::Id::new("fullscreen_chrome_fade"), visible, 0.25);
            if self.fullscreen_chrome_opacity > 0.01 {
                self.menus(ctx);
                self.toolbar(ctx);
            }
            if let Some(last) = self.fullscreen_chrome_last.filter(|_| visible) {
                ctx.request_repaint_after(Duration::from_secs(3).saturating_sub(now.duration_since(last)));
            }
        }
        if self.animation.is_some() && self.path.is_some() && !self.busy && self.loading.is_none() {
            if !self.animation_paused && self.dialog.is_none() && self.selection.is_none() {
                let now = Instant::now();
                if now >= self.animation_deadline {
                    let animation = self.animation.as_ref().unwrap();
                    if self.animation_index + 1 == animation.frames.len() {
                        self.animation_loops += 1;
                        if animation.loops.is_some_and(|limit| self.animation_loops >= limit) {
                            self.animation_paused = true;
                        }
                    }
                    if !self.animation_paused {
                        self.animation_index = (self.animation_index + 1) % animation.frames.len();
                    }
                    self.image = Some(animation.frames[self.animation_index].0.clone());
                    self.animation_deadline = now + animation.frames[self.animation_index].1;
                    self.has_alpha = self.image.as_ref().unwrap().pixels().any(|p| p[3] < 255);
                    self.update_texture(ctx);
                }
                ctx.request_repaint_after(self.animation_deadline.saturating_duration_since(now));
            } else {
                self.animation_deadline =
                    Instant::now() + self.animation.as_ref().unwrap().frames[self.animation_index].1;
            }
        }
        self.editor.sync_crop(self.ratio, self.dimensions());
        if !self.fullscreen {
            let toolbar_height = if self.settings.show_toolbar { TOOLBAR_BUTTON_SIZE } else { 0.0 };
            self.editor.panel(
                ctx,
                self.image.is_some() && !self.busy && self.loading.is_none(),
                self.menu_bottom + toolbar_height,
            );
        }
        if std::mem::take(&mut self.editor.text_requested) {
            if let Some(image) = &self.image {
                self.editor.text = Some(text_layer::TextLayer::new(image, self.editor.color));
                self.selection = None;
                self.slide = false;
                self.animation_paused = true;
                ctx.request_repaint();
            }
        }
        if let Some(apply) = self.editor.text.as_mut().and_then(|text| text.action.take()) {
            if let Some(text) = self.editor.text.take() {
                if apply {
                    if let (Some(im), Some(pixels)) = (
                        self.image
                            .clone()
                            .filter(|im| text.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, im))),
                        text.pixels,
                    ) {
                        self.busy = true;
                        let tx = self.tx.clone();
                        let context = ctx.clone();
                        std::thread::spawn(move || {
                            let mut result = (*im).clone();
                            image::imageops::overlay(
                                &mut result,
                                &*pixels,
                                i64::from(text.position[0] - text.inset),
                                i64::from(text.position[1] - text.inset),
                            );
                            let _ = tx.send(Message::Painted(im, Ok(result)));
                            context.request_repaint();
                        });
                    }
                }
            }
        }
        if std::mem::take(&mut self.editor.crop_requested) {
            if self.ratio.is_some() {
                self.begin_crop(self.ratio, false);
            } else {
                self.lossless = false;
                self.select_entire_image();
            }
        }
        match self.editor.crop_ratio_requested.take() {
            Some(editor::CropRatioRequest::Set(ratio)) => self.begin_crop(ratio, false),
            Some(editor::CropRatioRequest::Invert) => self.invert_crop_ratio(),
            None => {}
        }
        if let Some(apply) = self.editor.selection_action.take() {
            if let Some(floating) = self.editor.floating.take() {
                if apply && floating.offset != [0, 0] {
                    if let Some(im) = self
                        .image
                        .clone()
                        .filter(|im| floating.image.upgrade().is_some_and(|source| Arc::ptr_eq(&source, im)))
                    {
                        self.busy = true;
                        let tx = self.tx.clone();
                        let context = ctx.clone();
                        std::thread::spawn(move || {
                            let pixels =
                                paint::transfer(&im, floating.source, floating.offset, floating.copy);
                            let _ = tx.send(Message::Painted(im, Ok(pixels)));
                            context.request_repaint();
                        });
                    }
                }
            }
            self.editor.reset_gesture();
        }
        self.canvas(ctx);
        self.dialogs(ctx);
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone())) {
            if !self.busy && !self.editor.pending() && !matches!(self.dialog, Some(Dialog::Delete { .. })) {
                self.open(p);
            }
        }
        if self.slide
            && !self.paused
            && !self.busy
            && self.loading.is_none()
            && self.dialog.is_none()
            && self.error.is_none()
            && self.last_slide.elapsed().as_secs_f32() >= self.settings.slide_seconds
        {
            if self.index + 1 >= self.files.len() {
                self.index = 0;
                if let Some(p) = self.files.first().cloned() {
                    self.request_load(p);
                }
            } else {
                self.navigate(1);
            }
            self.last_slide = Instant::now();
        }
        ctx.set_cursor_icon(
            if self.fullscreen
                && self.hide_cursor
                && self.dialog.is_none()
                && self.fullscreen_chrome_opacity <= 0.01
            {
                egui::CursorIcon::None
            } else {
                egui::CursorIcon::Default
            },
        );
        let (w, h) = self.dimensions();
        let s = model::display_scale(
            self.fit,
            self.view_dimensions(),
            (self.canvas.width(), self.canvas.height()),
            self.zoom,
            self.pixel_ratio,
        )
        .0;
        let filename = self.display_name();
        let title = if self.image.is_some() {
            format!(
                "{filename}{} · {w} × {h} · {:.0}%{} — LumeView",
                if self.dirty { " *" } else { "" },
                s * self.pixel_ratio * 100.0,
                if self.files.is_empty() {
                    String::new()
                } else {
                    format!(" · {}/{}", self.index + 1, self.files.len())
                }
            )
        } else {
            "LumeView".into()
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        if self.busy
            || self.loading.is_some()
            || self.slide
            || self.notice.as_ref().map(|(_, t)| t.elapsed() < Duration::from_secs(4)).unwrap_or(false)
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Ok(s) = serde_json::to_string(&self.settings) {
            storage.set_string("settings", s);
        }
    }
}

/// winit 0.30 implements file drag and drop on X11 but not on Wayland.
fn supports_file_drop(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    !matches!(
        window.window_handle().map(|handle| handle.as_raw()),
        Ok(raw_window_handle::RawWindowHandle::Wayland(_))
    )
}

fn cat_icon() -> egui::IconData {
    let im = image::load_from_memory(include_bytes!("../assets/lumeview-cat.webp"))
        .expect("LumeView icon")
        .resize_exact(128, 128, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    egui::IconData { rgba: im.into_raw(), width: 128, height: 128 }
}
fn main() -> eframe::Result<()> {
    eframe::run_native(
        "LumeView",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(cat_icon())
                // Wayland/X11: matches LumeView.desktop so compositors show the right name and icon.
                // eframe also derives the settings directory from it, so keep it equal to the app name.
                .with_app_id("LumeView")
                .with_inner_size([1100.0, 780.0])
                .with_min_inner_size([480.0, 320.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn save_format_and_quality_persist_independently_of_export() {
        let mut settings: Settings = serde_json::from_str(r#"{"jpeg_quality":75}"#).unwrap();
        assert_eq!(settings.save_quality, save_dialog::DEFAULT_QUALITY);
        assert_eq!(settings.save_format, None);
        settings.remember_save(Format::Jxl, Some(60));
        let saved = serde_json::to_string(&settings).unwrap();
        let mut restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.save_format, Some(Format::Jxl));
        restored.remember_save(Format::Png, None);
        let saved = serde_json::to_string(&restored).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.save_format, Some(Format::Png));
        assert_eq!(restored.save_quality, 60);
        assert_eq!(restored.export_quality(Format::Jpeg), 75);
    }
    #[test]
    fn toolbar_button_defaults_apply_to_existing_settings() {
        let settings: Settings = serde_json::from_str(r#"{"show_toolbar":true}"#).unwrap();
        let buttons = settings.toolbar_buttons;
        assert!(settings.show_toolbar);
        assert!(buttons.open && buttons.recycle && buttons.information);
        assert!(!buttons.save && !buttons.previous && !buttons.next);
        assert!(buttons.zoom_out && buttons.zoom_in);
        assert_eq!(buttons.width(), 9.0 * TOOLBAR_BUTTON_SIZE);

        let saved: Settings =
            serde_json::from_str(r#"{"toolbar_buttons":{"open":false,"next":true}}"#).unwrap();
        assert!(!saved.toolbar_buttons.open);
        assert!(saved.toolbar_buttons.next && saved.toolbar_buttons.recycle);
        assert!(!saved.toolbar_buttons.previous);
        assert!(saved.toolbar_buttons.zoom_out && saved.toolbar_buttons.zoom_in);
    }

    #[test]
    fn toolbar_buttons_can_be_saved_independently() {
        let settings = Settings {
            toolbar_buttons: ToolbarButtons {
                open: false,
                save: true,
                previous: true,
                next: false,
                zoom_out: false,
                zoom_in: true,
                recycle: false,
                information: false,
            },
            ..Settings::default()
        };
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        let buttons = restored.toolbar_buttons;
        assert!(buttons.save && buttons.previous);
        assert!(!buttons.open && !buttons.next && !buttons.recycle && !buttons.information);
        assert!(!buttons.zoom_out && buttons.zoom_in);
        assert_eq!(buttons.width(), 7.0 * TOOLBAR_BUTTON_SIZE);
    }

    #[test]
    fn old_settings_keep_opaque_menus_and_transparency_persists() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.menu_transparency, 0);
        settings.menu_transparency = 100;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.menu_transparency, 100);
    }
    #[test]
    fn fullscreen_title_visibility_persists_when_disabled() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.show_art_title);
        assert_eq!(settings.title_background_transparency, 75);
        settings.title_background_transparency = 40;
        settings.show_art_title = false;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert!(!restored.show_art_title);
        assert_eq!(restored.title_background_transparency, 40);
    }
    #[test]
    fn zoom_alignment_defaults_to_center_and_persists() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.zoom_top_left);
        settings.zoom_top_left = true;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert!(restored.zoom_top_left);
    }
}
