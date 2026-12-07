//! The menu bar and the submenus it shares with the canvas context menu.

use crate::{
    app::{
        actions::FITS,
        dialogs::{geometry, Batch, Dialog, GoTo, ManualRatio, Rename, Resize},
        ui::widgets::item,
        App,
    },
    backend::Format,
    canvas_size, effects,
    i18n::t,
    model::{self, Crop, RATIOS},
    shortcuts::{self, Action},
};
use eframe::egui::{self, Color32, Pos2};
use std::path::Path;

impl App {
    pub(crate) fn menus(&mut self, ctx: &egui::Context) {
        let menu = egui::Area::new(egui::Id::new("menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                let font = egui::TextStyle::Button.resolve(ui.style());
                if self.chrome.fullscreen {
                    ui.set_opacity(self.chrome.opacity);
                }
                let menu_width = ["File", "Edit", "Image", "View", "Help"]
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
                        if self.background.busy
                            || self.document.loading.is_some()
                            || self.edits.editor.pending()
                            || matches!(self.feedback.dialog, Some(Dialog::Delete(..)))
                        {
                            ui.disable();
                        }
                        egui::menu::bar(ui, |ui| {
                            ui.menu_button(t("File"), |ui| {
                                self.file_menu(ui, ctx);
                            });
                            ui.menu_button(t("Edit"), |ui| {
                                self.edit_menu(ui, ctx);
                            });
                            ui.menu_button(t("Image"), |ui| {
                                self.image_menu(ui, ctx);
                            });
                            ui.menu_button(t("View"), |ui| {
                                self.view_menu(ui, ctx);
                            });
                            ui.menu_button(t("Help"), |ui| {
                                self.help_menu(ui);
                            });
                        });
                    });
            });
        self.chrome.menu_bottom = menu.response.rect.bottom();
        self.chrome.rect = menu.response.rect;
    }
    pub(crate) fn menu_visuals(&self, ui: &mut egui::Ui) {
        let alpha = ((100 - self.settings.menu_transparency.min(100)) as f32 * 2.55).round() as u8;
        let visuals = ui.visuals_mut();
        let c = visuals.panel_fill;
        visuals.panel_fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
        let c = visuals.window_fill;
        visuals.window_fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
    }
    pub(crate) fn view_rotation_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(t("Rotate view"), |ui| {
            if item(ui, "Rotate view 90° clockwise", &shortcuts::label(Action::RotateViewRight)) {
                self.rotate_view(Some(true));
            }
            if item(ui, "Rotate view 90° counterclockwise", &shortcuts::label(Action::RotateViewLeft)) {
                self.rotate_view(Some(false));
            }
            ui.add_enabled_ui(!self.view.rotation.is_default(), |ui| {
                if item(ui, "Reset view orientation", "") {
                    self.rotate_view(None);
                }
            });
        });
    }
    pub(crate) fn crop_choices(&mut self, ui: &mut egui::Ui, lossless: bool) {
        for (n, (label, ratio)) in RATIOS.iter().enumerate() {
            if item(ui, label, "") {
                self.settings.ratio = n;
                self.begin_crop(*ratio, lossless);
            }
        }
        ui.separator();
        if item(ui, "Custom aspect ratio", "") {
            self.feedback.dialog = Some(Dialog::ManualRatio(ManualRatio {
                width: self.settings.manual_ratio[0].to_string(),
                height: self.settings.manual_ratio[1].to_string(),
                lossless,
            }));
        }
    }
    /// The Arquivo menu: open, save, print, rename, export, batch, file moves and exit.
    fn file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if item(ui, "Open", &shortcuts::label(Action::Open)) {
            self.choose_open();
        }
        if item(ui, "Screen capture", &shortcuts::label(Action::Capture)) {
            self.feedback.dialog = Some(Dialog::Capture(Default::default()));
        }
        if item(ui, "New image", &shortcuts::label(Action::NewImage)) {
            self.feedback.dialog =
                Some(Dialog::NewImage(crate::app::dialogs::NewImage::new(self.dimensions())));
        }
        for (label, saved) in [("Recent files", false), ("Recently saved files", true)] {
            let list = if saved { &self.settings.recent_saved } else { &self.settings.recent };
            ui.add_enabled_ui(!list.is_empty(), |ui| {
                ui.menu_button(t(label), |ui| {
                    let list =
                        if saved { self.settings.recent_saved.clone() } else { self.settings.recent.clone() };
                    for path in list {
                        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        if ui.button(name).on_hover_text(path.display().to_string()).clicked() {
                            ui.close_menu();
                            self.open(path);
                        }
                    }
                    ui.separator();
                    if item(ui, "Clear the list", "") {
                        if saved {
                            self.settings.recent_saved.clear();
                        } else {
                            self.settings.recent.clear();
                        }
                    }
                });
            });
        }
        if item(ui, "Save image", &shortcuts::label(Action::Save)) {
            self.save_original();
        }
        if crate::platform::NATIVE_SAVE_DIALOG && item(ui, "Save with options", "") {
            let format = self.settings.save_format.unwrap_or(Format::Jpeg);
            self.save_with_options_dialog(format, self.settings.save_quality);
        }
        ui.add_enabled_ui(self.edits.selection.is_some() && !self.background.busy, |ui| {
            if item(ui, "Save selection as", &shortcuts::label(Action::SaveSelection)) {
                self.save_selection_as();
            }
        });
        if ui
            .add_enabled(
                self.document.image.is_some(),
                egui::Button::new(t("Print")).shortcut_text(shortcuts::label(Action::Print)),
            )
            .clicked()
        {
            ui.close_menu();
            self.print_image();
        }
        if item(ui, "Rename", &shortcuts::label(Action::Rename)) {
            if let Some(p) = &self.document.path {
                self.feedback.dialog = Some(Dialog::Rename(Rename {
                    name: p.file_stem().unwrap_or_default().to_string_lossy().into(),
                    extension: p.extension().unwrap_or_default().to_string_lossy().into_owned(),
                    focus: true,
                }));
            }
        }
        ui.menu_button(t("Metadata"), |ui| {
            if ui.selectable_label(self.chrome.exif.is_some(), t("EXIF window")).clicked() {
                ui.close_menu();
                self.chrome.exif = if self.chrome.exif.is_some() { None } else { Some(Default::default()) };
            }
            let jpeg = self.document.path.as_deref().is_some_and(crate::app::actions::is_jpeg);
            ui.add_enabled_ui(jpeg && !self.background.busy, |ui| {
                if item(ui, "Comment and IPTC", "") {
                    if let Some(bytes) = self.document.path.as_ref().and_then(|p| std::fs::read(p).ok()) {
                        self.feedback.dialog =
                            Some(Dialog::JpegText(Box::new(crate::app::dialogs::JpegText::new(&bytes))));
                    }
                }
                if item(ui, "EXIF date and time", "") {
                    let path = self.document.path.clone();
                    let bytes = path.as_ref().and_then(|p| std::fs::read(p).ok());
                    let modified = path
                        .and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
                        .map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local());
                    self.feedback.dialog = Some(Dialog::ExifDate(crate::app::dialogs::ExifDate::new(
                        bytes.as_deref(),
                        modified,
                    )));
                }
                if item(ui, "Lossless JPEG operations", &shortcuts::label(Action::LosslessOperations)) {
                    self.feedback.dialog = Some(Dialog::Lossless(Default::default()));
                }
            });
        });
        ui.menu_button(t("Multipage documents"), |ui| {
            let multipage = self.multipage();
            ui.add_enabled_ui(multipage, |ui| {
                if item(ui, "Next page", &shortcuts::label(Action::NextImage)) {
                    self.step_page(1);
                }
                if item(ui, "Previous page", &shortcuts::label(Action::PreviousImage)) {
                    self.step_page(-1);
                }
                if item(ui, "Edit pages", "") {
                    self.edit_pages();
                }
                if item(ui, "Extract all pages", "") {
                    self.extract_pages();
                }
            });
            if item(ui, "Create multipage document", "") {
                self.feedback.dialog =
                    Some(Dialog::Multipage(crate::app::dialogs::Multipage::new(self.document.path.clone())));
            }
            ui.add_enabled_ui(self.document.image.is_some(), |ui| {
                if item(ui, "Append the image to a TIFF or PDF", "") {
                    self.append_to_document();
                }
            });
        });
        ui.separator();
        ui.menu_button(t("Export"), |ui| {
            for (format, label, action) in [
                (Format::Png, "Export PNG (lossless)".to_owned(), Action::ExportPng),
                (
                    Format::Webp,
                    format!("Export WebP (Qlt {}%)", self.settings.webp_quality),
                    Action::ExportWebp,
                ),
                (
                    Format::Jpeg,
                    format!("Export JPEG (Qlt {}%)", self.settings.jpeg_quality),
                    Action::ExportJpeg,
                ),
                (
                    Format::Jxl,
                    format!("Export JPEG XL (Qlt {}%)", self.settings.jxl_quality),
                    Action::ExportJxl,
                ),
            ] {
                if item(ui, &label, &shortcuts::label(action)) {
                    self.export_dialog(format);
                }
            }
        });
        if let Some(pause) = self.background.batch_pause.clone() {
            let paused = pause.load(std::sync::atomic::Ordering::Relaxed);
            if item(ui, if paused { "Resume the batch" } else { "Pause the batch" }, "") {
                pause.store(!paused, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if item(ui, "Batch conversion", "") {
            let dest = self.document.path.as_ref().and_then(|p| p.parent()).unwrap_or(Path::new(".")).into();
            self.feedback.dialog = Some(Dialog::Batch(Box::new(Batch::new(dest))));
        }
        ui.separator();
        if item(ui, "Move file", &shortcuts::label(Action::MoveFile)) {
            self.move_file(false);
        }
        if item(ui, "Copy file", &shortcuts::label(Action::CopyFile)) {
            self.move_file(true);
        }
        if item(ui, "Move to recycle bin", &shortcuts::label(Action::Trash)) {
            self.confirm_delete(false);
        }
        if item(ui, "Delete permanently", &shortcuts::label(Action::DeletePermanently)) {
            self.confirm_delete(true);
        }
        ui.separator();
        if item(ui, "Exit", &shortcuts::label(Action::Cancel)) {
            self.close_program(ctx);
        }
    }
    /// The Edit menu: undo, clipboard, selection commands, search and preferences.
    fn edit_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use crate::selection::{Grid, Shape, Side};
        if item(ui, "Undo", &shortcuts::label(Action::Undo)) {
            self.undo(ctx);
        }
        if item(ui, "Redo", &shortcuts::label(Action::Redo)) {
            self.redo(ctx);
        }
        ui.separator();
        let selected = self.edits.selection.is_some() && !self.background.busy;
        ui.add_enabled_ui(selected, |ui| {
            if item(ui, "Cut", &shortcuts::label(Action::Cut)) {
                self.cut(ctx, false);
            }
            if item(ui, "Cut area outside selection", "") {
                self.cut(ctx, true);
            }
        });
        if item(ui, "Copy image / selection", &shortcuts::label(Action::Copy)) {
            self.clipboard_copy();
        }
        if item(ui, "Paste as new image", &shortcuts::label(Action::Paste)) {
            self.clipboard_paste(ctx);
        }
        ui.add_enabled_ui(selected, |ui| {
            if item(ui, "Paste into selection", "") {
                self.paste_into_selection(ctx);
            }
        });
        ui.add_enabled_ui(self.document.image.is_some(), |ui| {
            ui.menu_button(t("Paste beside the image"), |ui| {
                for (label, side) in [
                    ("On the left", Side::Left),
                    ("On the right", Side::Right),
                    ("Above", Side::Top),
                    ("Below", Side::Bottom),
                ] {
                    if item(ui, label, "") {
                        self.paste_beside(ctx, side);
                    }
                }
            });
        });
        ui.separator();
        if item(ui, "Select entire image", &shortcuts::label(Action::SelectAll)) {
            let (w, h) = self.dimensions();
            self.edits.selection = Some(Crop { x: 0, y: 0, w, h });
        }
        if item(ui, "Create custom selection", &shortcuts::label(Action::CustomSelection)) {
            self.custom_selection_dialog();
        }
        if item(ui, "Cancel selection", &shortcuts::label(Action::Cancel)) {
            self.edits.selection = None;
            self.edits.lossless = false;
        }
        ui.add_enabled_ui(self.edits.last_selection.is_some() && self.edits.selection.is_none(), |ui| {
            if item(ui, "Restore last selection", "") {
                self.restore_selection();
            }
        });
        ui.add_enabled_ui(selected, |ui| {
            if item(ui, "Maximize and center selection", "") {
                self.maximize_selection();
            }
        });
        ui.menu_button(t("Selection shape"), |ui| {
            for (label, shape) in
                [("Rectangle", Shape::Rectangle), ("Ellipse", Shape::Ellipse), ("Freehand", Shape::Freehand)]
            {
                if ui.radio_value(&mut self.settings.selection_shape, shape, t(label)).clicked() {
                    ui.close_menu();
                }
            }
        });
        ui.menu_button(t("Selection grid"), |ui| {
            for (label, grid) in [
                ("None", Grid::None),
                ("Thirds", Grid::Thirds),
                ("Quarters", Grid::Quarters),
                ("Golden section", Grid::GoldenSection),
            ] {
                if ui.radio_value(&mut self.settings.selection_grid, grid, t(label)).clicked() {
                    ui.close_menu();
                }
            }
        });
        ui.checkbox(&mut self.edits.inverted, t("Use inverted selection (effects act outside)"));
        ui.separator();
        ui.add_enabled_ui(self.document.image.is_some() && !self.background.busy, |ui| {
            if item(ui, "Insert text", &shortcuts::label(Action::InsertText)) {
                self.insert_text();
            }
            if item(ui, "Insert watermark image", "") {
                if let Some(image) = &self.document.image {
                    self.feedback.dialog =
                        Some(Dialog::Watermark(Box::new(crate::app::dialogs::Watermark::new(image))));
                }
            }
            if item(ui, "Highlight with a color", "") {
                self.effect_dialog(effects::Effect::ColorOverlay { color: [0; 3], opacity: 0.0 });
            }
        });
        ui.separator();
        ui.add_enabled_ui(selected, |ui| {
            ui.menu_button(t("Remove the selected strip"), |ui| {
                if item(ui, "Rows (horizontal strip)", "") {
                    self.remove_strip(ctx, false);
                }
                if item(ui, "Columns (vertical strip)", "") {
                    self.remove_strip(ctx, true);
                }
            });
            ui.menu_button(t("Insert a strip at the selection"), |ui| {
                if item(ui, "Rows (horizontal strip)", "") {
                    self.insert_strip(ctx, false);
                }
                if item(ui, "Columns (vertical strip)", "") {
                    self.insert_strip(ctx, true);
                }
            });
        });
        ui.add_enabled_ui(self.document.image.is_some() && !self.background.busy, |ui| {
            if item(ui, "Auto crop borders", &shortcuts::label(Action::AutoCrop)) {
                self.auto_crop(ctx, false);
            }
            if item(ui, "Auto crop borders: show the selection only", "") {
                self.auto_crop(ctx, true);
            }
            if item(ui, "Crop to the visible area", "") {
                self.crop_visible(ctx);
            }
            if item(ui, "Clear display", &shortcuts::label(Action::ClearDisplay)) {
                self.clear_display();
            }
        });
        ui.separator();
        if item(ui, "Find in folder", &shortcuts::label(Action::Search)) {
            self.feedback.dialog = Some(Dialog::Search(String::new()));
        }
        if item(ui, "Preferences", &shortcuts::label(Action::Preferences)) {
            self.feedback.dialog = Some(Dialog::Settings);
        }
    }
    /// The Imagem menu: panorama, information, crop, transforms, effects and resize.
    fn image_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if item(ui, "Create panorama", "") {
            self.panorama_dialog();
        }
        ui.separator();
        if item(ui, "Image information", &shortcuts::label(Action::Information)) {
            self.show_information();
        }
        ui.separator();
        ui.menu_button(t("Crop"), |ui| {
            self.crop_choices(ui, false);
        });
        let jpeg_crop = self.document.jpeg.is_some() && !self.edits.dirty;
        ui.add_enabled_ui(jpeg_crop, |ui| {
            ui.menu_button(t("Lossless JPEG selection"), |ui| {
                self.crop_choices(ui, true);
            });
        });
        let crop_active = self.edits.selection.is_some();
        ui.add_enabled_ui(crop_active && !self.background.busy && !self.chrome.fullscreen, |ui| {
            if item(ui, "Apply selection", &shortcuts::labels(&[Action::Confirm, Action::ApplyCrop])) {
                self.apply_crop(ctx);
            }
            if crop_active && item(ui, "Invert aspect ratio", "") {
                self.invert_crop_ratio();
            }
        });
        ui.separator();
        ui.menu_button(t("Transform"), |ui| {
            ui.add_enabled_ui(self.document.jpeg.is_some() && !self.edits.dirty, |ui| {
                ui.menu_button(t("Lossless JPEG rotation"), |ui| {
                    for (label, degrees) in [
                        ("Rotate 90° clockwise", 90),
                        ("Rotate 90° counterclockwise", 270),
                        ("Rotate 180°", 180),
                    ] {
                        if item(ui, label, "") {
                            self.rotate_lossless(degrees);
                        }
                    }
                });
            });
            if item(ui, "Rotate 90° clockwise", "") {
                self.edit(ctx, image::imageops::rotate90);
            }
            if item(ui, "Rotate 180°", "") {
                self.edit(ctx, image::imageops::rotate180);
            }
            if item(ui, "Rotate 90° counterclockwise", "") {
                self.edit(ctx, image::imageops::rotate270);
            }
            if item(ui, "Flip horizontally", "") {
                self.edit(ctx, image::imageops::flip_horizontal);
            }
            if item(ui, "Flip vertically", "") {
                self.edit(ctx, image::imageops::flip_vertical);
            }
            ui.separator();
            if item(ui, "Fine rotation", &shortcuts::label(Action::FineRotation)) {
                self.geometry_dialog(geometry::ROTATION);
            }
            if item(ui, "Straighten by drawing a line", "") {
                self.start_straighten();
            }
            if item(ui, "Skew", "") {
                self.geometry_dialog(geometry::SKEW);
            }
        });
        ui.menu_button(t("Frames and shapes"), |ui| {
            if item(ui, "Add border / frame", &shortcuts::label(Action::Frame)) {
                self.geometry_dialog(geometry::FRAME);
            }
            if item(ui, "Shape and rounded corners", "") {
                self.geometry_dialog(geometry::MASK);
            }
            if item(ui, "Drop shadow", "") {
                self.geometry_dialog(geometry::SHADOW);
            }
            if item(ui, "Create tiled image", "") {
                self.geometry_dialog(geometry::TILE);
            }
        });
        ui.menu_button(t("Effects"), |ui| self.effects_menu(ui));
        ui.add_enabled_ui(self.document.image.is_some() && !self.background.busy, |ui| {
            if item(ui, "Recognize text (OCR)", "") {
                self.feedback.dialog = Some(Dialog::Ocr(Box::new(crate::app::dialogs::Ocr::new())));
            }
            if item(ui, "Palette", "") {
                if let Some(image) = &self.document.image {
                    match crate::app::dialogs::Palette::new(image) {
                        Some(palette) => self.feedback.dialog = Some(Dialog::Palette(palette)),
                        None => self.toast("The image has more than 256 colors: reduce its colors first."),
                    }
                }
            }
        });
        if item(ui, "Resize", &shortcuts::label(Action::Resize)) {
            let (w, h) = self.dimensions();
            self.feedback.dialog = Some(Dialog::Resize(Resize::new((w, h))));
        }
        ui.add_enabled_ui(
            self.document.image.is_some() && !self.background.busy && self.document.loading.is_none(),
            |ui| {
                if item(ui, "Canvas Size", "") {
                    self.feedback.dialog =
                        Some(Dialog::CanvasSize(canvas_size::Dialog::new(self.dimensions())));
                }
                if item(ui, "Export image tiles", "") {
                    self.feedback.dialog =
                        Some(Dialog::ExportTiles(crate::app::dialogs::ExportTiles::default()));
                }
            },
        );
    }
    /// The Effects submenu: effects without settings apply at once, the others open the Effects
    /// dialog on their entry.
    fn effects_menu(&mut self, ui: &mut egui::Ui) {
        use effects::{Channel, Effect};
        if item(ui, "Effects browser", "") {
            self.effect_dialog(Effect::Corrections(effects::Corrections::default()));
        }
        ui.separator();
        if item(ui, "Black and white", &shortcuts::label(Action::Grayscale)) {
            self.apply_effect(Effect::Grayscale);
        }
        if item(ui, "Sepia", "") {
            self.apply_effect(Effect::Sepia);
        }
        ui.menu_button(t("Negative"), |ui| {
            if item(ui, "All channels", &shortcuts::label(Action::Negative)) {
                self.apply_effect(Effect::Negative);
            }
            for (label, channel) in [
                ("Red channel", Channel::Red),
                ("Green channel", Channel::Green),
                ("Blue channel", Channel::Blue),
            ] {
                if item(ui, label, "") {
                    self.apply_effect(Effect::InvertChannel(channel));
                }
            }
        });
        ui.menu_button(t("Swap colors"), |ui| {
            for (order, label) in effects::SWAPS {
                if item(ui, label, "") {
                    self.apply_effect(Effect::SwapChannels(order));
                }
            }
        });
        ui.menu_button(t("Show channel"), |ui| {
            for (label, channel) in [
                ("Red channel", Channel::Red),
                ("Green channel", Channel::Green),
                ("Blue channel", Channel::Blue),
                ("Alpha channel", Channel::Alpha),
            ] {
                if item(ui, label, "") {
                    self.apply_effect(Effect::ShowChannel(channel));
                }
            }
        });
        ui.separator();
        if item(ui, "Auto-adjust colors", &shortcuts::label(Action::AutoAdjustColors)) {
            self.apply_effect(Effect::AutoLevels);
        }
        for (label, effect) in [
            ("Color corrections", Effect::Corrections(effects::Corrections::default())),
            ("Curves", Effect::Curves(effects::Curves::default())),
            ("Brightness and contrast", Effect::BrightnessContrast { brightness: 0.0, contrast: 0.0 }),
            ("Saturation", Effect::Saturation(100.0)),
            ("Warm or cool tones", Effect::Temperature(0.0)),
            ("Replace color", Effect::ReplaceColor { from: [0; 3], to: [0; 3], tolerance: 0 }),
            ("Reduce colors", Effect::ReduceColors { colors: 256, dither: true }),
            ("Posterize", Effect::Posterize(4)),
            (
                "Transparency",
                Effect::Transparency { by_color: true, color: [0; 3], tolerance: 0, opacity: 100.0 },
            ),
        ] {
            if item(ui, label, "") {
                self.effect_dialog(effect);
            }
        }
        ui.separator();
        if item(ui, "Sharpen", &shortcuts::label(Action::Sharpen)) {
            self.apply_last_effect(Effect::Sharpen(0));
        }
        for (label, effect) in [("Blur", Effect::Blur(0.0)), ("Median filter", Effect::Median(0))] {
            if item(ui, label, "") {
                self.effect_dialog(effect);
            }
        }
        if item(ui, "Red-eye reduction", &shortcuts::label(Action::RedEye)) {
            self.apply_last_effect(Effect::RedEye(effects::EyeColor::Red));
        }
        ui.menu_button(t("Artistic effects"), |ui| {
            if item(ui, "Emboss", "") {
                self.apply_effect(Effect::Emboss);
            }
            if item(ui, "Edge detection", "") {
                self.apply_effect(Effect::Edges);
            }
            for (label, effect) in [
                ("Oil paint", Effect::OilPaint(0)),
                ("Explosion", Effect::Explosion(0)),
                ("Pixelize", Effect::Pixelize(0)),
                ("3D button", Effect::Button3d(0)),
                ("Stained glass", Effect::StainedGlass(0)),
                (
                    "Tilt-shift (miniature)",
                    Effect::TiltShift {
                        focus: crate::filters::Focus { center: 0.0, size: 0.0, circle: false },
                        blur: 0.0,
                        saturation: 0.0,
                    },
                ),
            ] {
                if item(ui, label, "") {
                    self.effect_dialog(effect);
                }
            }
        });
    }
    /// The Exibir menu: bars, view rotation, reload, slideshow, fullscreen and zoom.
    fn view_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.animation.current.is_some() {
            if ui
                .checkbox(
                    &mut self.animation.paused,
                    format!("{} ({})", t("Pause GIF animation"), shortcuts::label(Action::PauseAnimation)),
                )
                .changed()
            {
                self.animation.loops = 0;
            }
            if item(ui, "Extract all frames", "") {
                self.extract_frames();
            }
        }
        ui.checkbox(&mut self.settings.show_toolbar, t("Toolbar"));
        ui.checkbox(
            &mut self.edits.editor.enabled,
            format!("{} ({})", t("Paint dialog"), shortcuts::label(Action::PaintPanel)),
        );
        ui.checkbox(&mut self.settings.show_status_bar, t("Status bar"));
        ui.menu_button(t("Fixed grid over the image"), |ui| {
            for (label, spacing) in [
                ("Off", 0),
                ("Every 25 pixels", 25),
                ("Every 50 pixels", 50),
                ("Every 100 pixels", 100),
                ("Every 200 pixels", 200),
            ] {
                if ui.radio_value(&mut self.settings.fixed_grid, spacing, t(label)).clicked() {
                    ui.close_menu();
                }
            }
        });
        if ui.checkbox(&mut self.settings.show_title_bar, t("Title bar")).changed() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.settings.show_title_bar));
        }
        ui.separator();
        ui.menu_button(t("Sort files by"), |ui| {
            use model::SortKey;
            let before = self.settings.sort;
            for (label, key) in [
                ("Name (numbers by value)", SortKey::NaturalName),
                ("Name", SortKey::Name),
                ("Date modified", SortKey::Modified),
                ("Date taken (EXIF)", SortKey::Taken),
                ("File size", SortKey::Size),
                ("Extension", SortKey::Extension),
            ] {
                ui.radio_value(&mut self.settings.sort.key, key, t(label));
            }
            ui.separator();
            ui.checkbox(&mut self.settings.sort.descending, t("Descending"));
            if self.settings.sort != before {
                self.resort_folder();
            }
        });
        if item(ui, "Go to image", &shortcuts::label(Action::GoTo)) && !self.document.files.is_empty() {
            self.feedback.dialog = Some(Dialog::GoTo(GoTo { number: String::new(), focus: true }));
        }
        ui.checkbox(
            &mut self.settings.lock_zoom,
            format!("{} ({})", t("Lock the zoom between images"), shortcuts::label(Action::LockZoom)),
        );
        ui.checkbox(
            &mut self.settings.keep_scroll,
            format!(
                "{} ({})",
                t("Keep the scroll position between images"),
                shortcuts::label(Action::KeepScroll)
            ),
        );
        if item(ui, "Fit the window to the image", "") {
            self.fit_window_to_image(ctx);
        }
        ui.separator();
        ui.checkbox(
            &mut self.chrome.histogram,
            format!("{} ({})", t("Histogram"), shortcuts::label(Action::Histogram)),
        );
        ui.add_enabled_ui(self.document.image.is_some(), |ui| {
            if item(ui, "Compare images", "") {
                if let Some(image) = self.document.image.clone() {
                    self.feedback.dialog =
                        Some(Dialog::Compare(Box::new(crate::app::dialogs::Compare::new(image))));
                }
            }
        });
        ui.menu_button(t("Watched folder"), |ui| {
            let watching = self.background.watch.is_some();
            if ui.selectable_label(watching, t("Watch the folder for new images")).clicked() {
                ui.close_menu();
                self.toggle_watch();
            }
            if item(ui, "Watch another folder", "") {
                self.watch_chosen_folder();
            }
            ui.separator();
            ui.checkbox(&mut self.settings.watch_subfolders, t("Include subfolders"));
            ui.checkbox(&mut self.settings.watch_list_only, t("Only add new images to the list"));
        });
        ui.checkbox(&mut self.settings.fit_window_to_images, t("Resize the window to each image"));
        ui.separator();
        self.view_rotation_menu(ui);
        if item(ui, "Reload image and folder", &shortcuts::label(Action::Reload)) {
            if let Some(p) = self.source_path() {
                self.open(p);
            }
        }
        if item(
            ui,
            if self.slideshow.active { "Stop slideshow" } else { "Start slideshow" },
            &shortcuts::label(Action::Slideshow),
        ) {
            self.toggle_slideshow();
        }
        if item(ui, "Slideshow options and exports", "") {
            self.feedback.dialog = Some(Dialog::Slideshow(Default::default()));
        }
        if self.slideshow.active
            && item(
                ui,
                if self.slideshow.paused { "Resume" } else { "Pause" },
                &shortcuts::label(Action::PauseSlideshow),
            )
        {
            self.slideshow.paused = !self.slideshow.paused;
        }

        ui.separator();

        if item(ui, "Fullscreen / window", &shortcuts::labels(&[Action::Confirm, Action::ToggleFullscreen])) {
            self.toggle_fullscreen(ctx);
        }
        ui.menu_button(t("Zoom"), |ui| {
            if item(ui, "Zoom in", &shortcuts::label(Action::ZoomIn)) {
                self.zoom_by(1.25);
            }
            if item(ui, "Zoom out", &shortcuts::label(Action::ZoomOut)) {
                self.zoom_by(0.8);
            }
            ui.separator();
            for (label, fit) in FITS {
                if item(ui, label, "") {
                    self.set_fit(fit);
                }
            }
        });
    }
    /// The Ajuda menu, sized to fit the shortcut label.
    fn help_menu(&mut self, ui: &mut egui::Ui) {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let font = egui::TextStyle::Button.resolve(ui.style());
        let measure = |text: String| {
            ui.painter().layout_no_wrap(text, font.clone(), ui.visuals().text_color()).size().x
        };
        let width =
            (measure(t("Shortcuts")) + measure(shortcuts::label(Action::Help)) + ui.spacing().item_spacing.x)
                .max(measure(t("About")))
                + 2.0 * ui.spacing().button_padding.x
                + 4.0;
        ui.set_width(width);
        if item(ui, "Shortcuts", &shortcuts::label(Action::Help)) {
            self.feedback.dialog = Some(Dialog::Help);
        }
        if item(ui, "About", "") {
            self.feedback.dialog = Some(Dialog::About);
        }
    }
}
