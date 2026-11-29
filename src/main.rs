#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod ai_webp;
mod animation;
mod app;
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
mod jobs;
mod jxl_metadata;
mod loader;
mod model;
mod paint;
mod panorama;
mod platform;
mod preferences;
mod publish;
mod remove;
mod save_dialog;
mod save_guard;
mod save_metadata;
mod shortcuts;
mod text_layer;
mod tiles;
mod ui_fonts;
mod view_rotation;
use app::App;
use eframe::egui;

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
