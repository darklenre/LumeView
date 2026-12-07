//! Modal dialogs: the shared window frame and one module per dialog.

mod about;
mod batch;
mod canvas_size;
mod compare;
mod confirmations;
mod contact_sheet;
mod custom_selection;
mod dependencies;
mod effect;
mod export_tiles;
pub(crate) mod geometry;
mod go_to;
mod help;
mod information;
mod jpeg_tools;
mod manual_ratio;
mod multipage;
mod new_image;
mod page_editor;
mod palette;
mod panorama;
mod rename;
mod resize;
mod save_as;
mod save_original;
mod search;
mod settings;
mod slideshow;
mod tools;
mod watermark;

pub(crate) use batch::{Batch, BatchProfile};
pub(crate) use compare::Compare;
pub(crate) use confirmations::{Delete, Unsaved};
pub(crate) use contact_sheet::ContactSheet;
pub(crate) use custom_selection::CustomSelection;
pub(crate) use export_tiles::ExportTiles;
pub(crate) use geometry::{Geometry, Operation as GeometryOperation};
pub(crate) use go_to::{wildcard, GoTo};
pub(crate) use jpeg_tools::{ExifDate, JpegText, LosslessDialog};
pub(crate) use manual_ratio::ManualRatio;
pub(crate) use multipage::Multipage;
pub(crate) use new_image::NewImage;
pub(crate) use page_editor::PageEditor;
pub(crate) use palette::Palette;
pub(crate) use panorama::Panorama;
pub(crate) use rename::Rename;
pub(crate) use resize::Resize;
pub(crate) use save_as::SaveAs;
pub(crate) use slideshow::SlideshowDialog;
pub(crate) use tools::{Capture, Ocr, PrintSetup};
pub(crate) use watermark::Watermark;

use super::{ui::widgets::dialog_header, App};
use crate::{dialog_art, effects, i18n::t};
use eframe::egui::{self, Sense, Vec2};
use std::path::PathBuf;

/// An action postponed until the user decides about unsaved changes.
pub(crate) enum PendingAction {
    Open(PathBuf),
    Load(PathBuf),
    Navigate(isize),
    Paste,
    Panorama,
    Delete(bool),
    Close,
    Clear,
    NewImage(u32, u32, [u8; 4]),
    Page(usize),
}

/// The open modal dialog and its state.
pub(crate) enum Dialog {
    Saving { close_selected: bool },
    Effect(Box<effects::Adjustment>),
    GoTo(GoTo),
    Panorama(Panorama),
    ManualRatio(ManualRatio),
    Unsaved(Unsaved),
    FolderEnd { selected: usize },
    Rename(Rename),
    Resize(Resize),
    CanvasSize(crate::canvas_size::Dialog),
    Delete(Delete),
    Help,
    About,
    Information,
    SaveOriginal(PathBuf),
    SaveAs(SaveAs),
    Dependencies,
    Settings,
    Search(String),
    Batch(Box<Batch>),
    CustomSelection(CustomSelection),
    Geometry(Box<Geometry>),
    NewImage(NewImage),
    ExportTiles(ExportTiles),
    Watermark(Box<Watermark>),
    Compare(Box<Compare>),
    Multipage(Multipage),
    Palette(Palette),
    Lossless(LosslessDialog),
    JpegText(Box<JpegText>),
    ExifDate(ExifDate),
    Slideshow(SlideshowDialog),
    ContactSheet(ContactSheet),
    Capture(Capture),
    Ocr(Box<Ocr>),
    PrintSetup(Box<PrintSetup>),
    PageEditor(Box<PageEditor>),
}

/// Whether a dialog stays open after the current frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Keep,
    Close,
}

impl Dialog {
    /// The untranslated window title.
    fn title(&self) -> &'static str {
        match self {
            Dialog::Saving { .. } => "Saving image",
            Dialog::Effect(..) => "Effects",
            Dialog::GoTo(..) => "Go to image",
            Dialog::Panorama(..) => "Create panorama",
            Dialog::Unsaved(..) => "Unsaved changes",
            Dialog::FolderEnd { .. } => "End of folder",
            Dialog::Rename(..) => "Rename file",
            Dialog::ManualRatio(..) => "Custom aspect ratio",
            Dialog::Resize(..) => "Resize",
            Dialog::CanvasSize(..) => "Canvas Size",
            Dialog::Delete(..) => "Delete file",
            Dialog::Help => "LumeView · Shortcuts",
            Dialog::About => "About LumeView",
            Dialog::Information => "Image information",
            Dialog::SaveOriginal(_) => "Save in original format",
            Dialog::SaveAs(..) => "Save image",
            Dialog::Dependencies => "Dependencies",
            Dialog::Settings => "Preferences",
            Dialog::Search(_) => "Find in folder",
            Dialog::Batch(..) => "Batch conversion",
            Dialog::CustomSelection(..) => "Create custom selection",
            Dialog::Geometry(..) => "Transform",
            Dialog::NewImage(..) => "New image",
            Dialog::ExportTiles(..) => "Export image tiles",
            Dialog::Watermark(..) => "Insert watermark image",
            Dialog::Compare(..) => "Compare images",
            Dialog::Multipage(..) => "Create multipage document",
            Dialog::Palette(..) => "Palette",
            Dialog::Lossless(..) => "Lossless JPEG operations",
            Dialog::JpegText(..) => "Comment and IPTC",
            Dialog::ExifDate(..) => "EXIF date and time",
            Dialog::Slideshow(..) => "Slideshow",
            Dialog::ContactSheet(..) => "Contact sheet",
            Dialog::Capture(..) => "Screen capture",
            Dialog::Ocr(..) => "Recognize text (OCR)",
            Dialog::PrintSetup(..) => "Print",
            Dialog::PageEditor(..) => "Edit pages",
        }
    }

    /// The artwork shown to the right of the content, with the content width.
    fn artwork(&self) -> Option<(dialog_art::Kind, f32)> {
        match self {
            Dialog::Delete(..) => Some((dialog_art::Kind::Delete, 440.0)),
            Dialog::Rename(..) => Some((dialog_art::Kind::Rename, 400.0)),
            Dialog::Settings => Some((dialog_art::Kind::Preferences, 760.0)),
            Dialog::Batch(..) => Some((dialog_art::Kind::Batch, 620.0)),
            _ => None,
        }
    }
}

impl App {
    /// Shows the pending error message if there is one, otherwise the open dialog.
    ///
    /// The dialog is taken out of `feedback.dialog` while it renders. It is put back when it stays
    /// open; when it closes, whatever the dialog stored in `feedback.dialog` meanwhile (a follow-up
    /// dialog such as `Dependencies`, or one opened by the action it ran) stays.
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(e) = self.feedback.error.clone() {
            self.show_error(ctx, &e);
            return;
        }
        let Some(mut dialog) = self.feedback.dialog.take() else {
            return;
        };
        let mut keep = true;
        let title = dialog.title();
        let art_kind = dialog.artwork();
        let artwork = art_kind.map(|(kind, width)| (self.dialog_art.texture(ctx, kind), width));
        let shortcuts_art =
            matches!(dialog, Dialog::Help).then(|| self.dialog_art.texture(ctx, dialog_art::Kind::Shortcuts));
        let information_width = (ctx.screen_rect().width() - 64.0).clamp(120.0, 760.0);
        let information_height = (ctx.screen_rect().height() - 220.0).clamp(80.0, 480.0);
        egui::Window::new(t(title))
            .title_bar(false)
            .frame(egui::Frame::window(&ctx.style()).inner_margin(16.0).corner_radius(8))
            .collapsible(false)
            .resizable(matches!(dialog, Dialog::Help | Dialog::Search(_)))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(
                    artwork.as_ref().map(|(_, width)| *width + dialog_art::DISPLAY_SIZE + 16.0).unwrap_or(
                        if matches!(dialog, Dialog::Information) { information_width } else { 650.0 },
                    ),
                );
                if matches!(dialog, Dialog::Information) {
                    ui.set_width(information_width);
                }
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                ui.spacing_mut().button_padding = Vec2::new(14.0, 7.0);
                ui.add_space(6.0);
                if let Some((_, width)) = &artwork {
                    ui.set_width(*width + dialog_art::DISPLAY_SIZE + 16.0);
                }
                if dialog_header(ui, title) {
                    keep = false;
                }
                let mut content = |ui: &mut egui::Ui| {
                    let outcome = show_content(
                        self,
                        ui,
                        &mut dialog,
                        information_width,
                        information_height,
                        shortcuts_art.as_ref(),
                    );
                    if outcome == Outcome::Close {
                        keep = false;
                    }
                };
                if let Some((texture, width)) = &artwork {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.vertical(|ui| {
                            ui.set_width(*width);
                            content(ui);
                        });
                        ui.add(
                            egui::Image::new((texture.id(), Vec2::splat(dialog_art::DISPLAY_SIZE)))
                                .sense(Sense::hover()),
                        );
                    });
                } else {
                    content(ui);
                }
                if !matches!(
                    dialog,
                    Dialog::Saving { .. }
                        | Dialog::Delete(..)
                        | Dialog::FolderEnd { .. }
                        | Dialog::Unsaved(..)
                        | Dialog::CanvasSize(..)
                ) {
                    ui.add_space(4.0);
                    ui.separator();
                    let label = if matches!(
                        dialog,
                        Dialog::Effect(..)
                            | Dialog::CustomSelection(..)
                            | Dialog::Geometry(..)
                            | Dialog::NewImage(..)
                            | Dialog::ExportTiles(..)
                            | Dialog::Watermark(..)
                            | Dialog::Multipage(..)
                            | Dialog::Palette(..)
                            | Dialog::Lossless(..)
                            | Dialog::JpegText(..)
                            | Dialog::ExifDate(..)
                            | Dialog::Slideshow(..)
                            | Dialog::ContactSheet(..)
                            | Dialog::Capture(..)
                            | Dialog::PrintSetup(..)
                            | Dialog::PageEditor(..)
                            | Dialog::Rename(..)
                            | Dialog::Resize(..)
                            | Dialog::ManualRatio(..)
                            | Dialog::SaveOriginal(_)
                            | Dialog::SaveAs(..)
                            | Dialog::Batch(..)
                    ) {
                        "Cancel"
                    } else {
                        "Close"
                    };
                    if ui.button(t(label)).clicked() {
                        keep = false;
                    }
                }
                ui.add_space(4.0);
            });
        if keep {
            self.feedback.dialog = Some(dialog);
        } else if matches!(dialog, Dialog::Saving { .. }) {
            self.background.saves.cancel_wait();
        }
    }

    /// Shows the error message `e` in a modal that clears `feedback.error` when dismissed.
    fn show_error(&mut self, ctx: &egui::Context, e: &str) {
        egui::Modal::new(egui::Id::new("error-dialog"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(16.0).corner_radius(8))
            .show(ctx, |ui| {
                ui.set_width(480.0);
                if dialog_header(ui, "Notice") {
                    self.feedback.error = None;
                }
                ui.label(e);
                if ui.button(t("OK")).clicked() {
                    self.feedback.error = None;
                }
            });
    }
}

/// Renders the content of `dialog` below the shared header.
fn show_content(
    app: &mut App,
    ui: &mut egui::Ui,
    dialog: &mut Dialog,
    information_width: f32,
    information_height: f32,
    shortcuts_art: Option<&egui::TextureHandle>,
) -> Outcome {
    match dialog {
        Dialog::Saving { close_selected } => confirmations::show_saving(app, ui, close_selected),
        Dialog::GoTo(state) => go_to::show(app, ui, state),
        Dialog::Unsaved(state) => confirmations::show_unsaved(app, ui, state),
        Dialog::FolderEnd { selected } => confirmations::show_folder_end(app, ui, selected),
        Dialog::Rename(state) => rename::show(app, ui, state),
        Dialog::ManualRatio(state) => manual_ratio::show(app, ui, state),
        Dialog::Effect(adjustment) => effect::show(app, ui, adjustment),
        Dialog::Resize(state) => resize::show(app, ui, state),
        Dialog::CustomSelection(state) => custom_selection::show(app, ui, state),
        Dialog::Geometry(state) => geometry::show(app, ui, state),
        Dialog::NewImage(state) => new_image::show(app, ui, state),
        Dialog::ExportTiles(state) => export_tiles::show(app, ui, state),
        Dialog::Watermark(state) => watermark::show(app, ui, state),
        Dialog::Compare(state) => compare::show(app, ui, state),
        Dialog::Multipage(state) => multipage::show(app, ui, state),
        Dialog::Palette(state) => palette::show(app, ui, state),
        Dialog::Lossless(state) => jpeg_tools::show_lossless(app, ui, state),
        Dialog::JpegText(state) => jpeg_tools::show_text(app, ui, state),
        Dialog::ExifDate(state) => jpeg_tools::show_date(app, ui, state),
        Dialog::Slideshow(state) => slideshow::show(app, ui, state),
        Dialog::ContactSheet(state) => contact_sheet::show(app, ui, state),
        Dialog::Capture(state) => tools::show_capture(app, ui, state),
        Dialog::Ocr(state) => tools::show_ocr(app, ui, state),
        Dialog::PrintSetup(state) => tools::show_print(app, ui, state),
        Dialog::PageEditor(state) => page_editor::show(app, ui, state),
        Dialog::CanvasSize(state) => canvas_size::show(app, ui, state),
        Dialog::Delete(state) => confirmations::show_delete(app, ui, state),
        Dialog::Information => information::show(app, ui, information_width, information_height),
        Dialog::SaveAs(state) => save_as::show(app, ui, state),
        Dialog::SaveOriginal(path) => save_original::show(app, ui, path),
        Dialog::Settings => settings::show(app, ui),
        Dialog::Dependencies => dependencies::show(ui),
        Dialog::About => about::show(app, ui),
        Dialog::Help => help::show(ui, shortcuts_art),
        Dialog::Search(query) => search::show(app, ui, query),
        Dialog::Panorama(state) => panorama::show(app, ui, state),
        Dialog::Batch(state) => batch::show(app, ui, state),
    }
}
