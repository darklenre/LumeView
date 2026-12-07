#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ai_webp;
mod animation;
mod app;
mod backend;
mod batch;
mod canvas_size;
mod colors;
mod comic;
mod dialog_art;
mod editor;
mod effects;
mod error;
mod exif_edit;
mod filters;
mod generation;
mod geometry;
mod heal_preview;
mod i18n;
mod icons;
mod image_details;
mod information_panel;
mod jobs;
mod jpeg_meta;
mod jxl_metadata;
mod loader;
mod lossless;
mod model;
mod music;
mod pages;
mod paint;
mod panorama;
mod pixels;
mod platform;
mod preferences;
mod print_layout;
mod publish;
mod remove;
mod save_dialog;
mod save_guard;
mod save_metadata;
mod selection;
mod sheets;
mod shortcuts;
mod slideshow;
mod text_layer;
mod text_style;
mod tiles;
mod ui_fonts;
mod view_rotation;
use app::App;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let preload = initial.as_deref().and_then(loader::Preload::start);
    eframe::run_native(
        "LumeView",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(icons::cat_icon().clone())
                // Wayland/X11: matches LumeView.desktop so compositors show the right name and icon.
                // eframe also derives the settings directory from it, so keep it equal to the app name.
                .with_app_id("LumeView")
                .with_inner_size([1100.0, 780.0])
                .with_min_inner_size([480.0, 320.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc, initial, preload)))),
    )
}
