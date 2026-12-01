//! Confirmation dialogs: closing while saving, unsaved changes, end of folder and delete.

use super::{Outcome, PendingAction};
use crate::{
    app::{ui::widgets::dialog_file, App},
    i18n::t,
};
use eframe::egui::{self, Color32, Key};
use std::time::Instant;

/// State of the unsaved-changes confirmation.
pub(crate) struct Unsaved {
    /// What to do once the changes are discarded.
    pub(crate) action: Option<PendingAction>,
    pub(crate) cancel_selected: bool,
}

/// State of the delete confirmation.
pub(crate) struct Delete {
    /// Delete permanently instead of moving to the recycle bin.
    pub(crate) permanent: bool,
    pub(crate) cancel_selected: bool,
}

/// Asks whether to wait for a running save or close anyway.
pub(super) fn show_saving(app: &mut App, ui: &mut egui::Ui, close_selected: &mut bool) -> Outcome {
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    ui.set_width(440.0);
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(t("The image is still being saved."));
    });
    ui.label(t("Closing now may interrupt saving and leave a temporary file."));
    let (switch, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, Key::Tab)
                || i.consume_key(egui::Modifiers::SHIFT, Key::Tab)
                || i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)
                || i.consume_key(egui::Modifiers::NONE, Key::ArrowRight),
            i.consume_key(egui::Modifiers::NONE, Key::Enter),
        )
    });
    if switch {
        *close_selected = !*close_selected;
    }
    ui.horizontal(|ui| {
        let wait = ui.button(t("Wait"));
        if !*close_selected {
            wait.request_focus();
        }
        if wait.clicked() || (enter && !*close_selected) {
            app.background.saves.wait();
        }
        let close = ui.button(t("Close anyway"));
        if *close_selected {
            close.request_focus();
        }
        if close.clicked() || (enter && *close_selected) {
            app.background.force_close = true;
            outcome = Outcome::Close;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    });
    if app.background.saves.waiting() {
        ui.small(t("The app will close when saving finishes."));
    }
    outcome
}

/// Asks whether to discard unsaved changes and then runs the pending action.
pub(super) fn show_unsaved(app: &mut App, ui: &mut egui::Ui, state: &mut Unsaved) -> Outcome {
    let Unsaved { action, cancel_selected } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    ui.set_width(440.0);
    ui.label(t("This image has unsaved changes. Discard them?"));
    let (tab, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, Key::Tab) || i.consume_key(egui::Modifiers::SHIFT, Key::Tab),
            i.consume_key(egui::Modifiers::NONE, Key::Enter),
        )
    });
    if tab {
        *cancel_selected = !*cancel_selected;
    }
    ui.horizontal(|ui| {
        let discard = ui.button(t("Discard changes"));
        if !*cancel_selected {
            discard.request_focus();
        }
        if discard.clicked() || (enter && !*cancel_selected) {
            outcome = Outcome::Close;
            app.edits.dirty = false;
            if let Some(action) = action.take() {
                match action {
                    PendingAction::Open(p) => app.open(p),
                    PendingAction::Load(p) => {
                        app.document.index =
                            app.document.files.iter().position(|f| f == &p).unwrap_or(app.document.index);
                        app.request_load(p);
                    }
                    PendingAction::Navigate(delta) => app.navigate(delta),
                    PendingAction::Paste => app.clipboard_paste(ctx),
                    PendingAction::Panorama => app.panorama_dialog(),
                    PendingAction::Delete(permanent) => app.delete(permanent),
                    PendingAction::Close => app.close_program(ctx),
                    PendingAction::Clear => app.clear_display(),
                    PendingAction::NewImage(w, h, color) => app.new_image(ctx, w, h, color),
                    PendingAction::Page(page) => app.show_page(page),
                }
            }
        }
        let cancel = ui.button(t("Cancel"));
        if *cancel_selected {
            cancel.request_focus();
        }
        if cancel.clicked() || (enter && *cancel_selected) {
            outcome = Outcome::Close;
        }
    });
    outcome
}

/// Offers to restart the folder or open another image after the last one.
pub(super) fn show_folder_end(app: &mut App, ui: &mut egui::Ui, selected: &mut usize) -> Outcome {
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    let (next, previous, enter) = ctx.input_mut(|i| {
        let next = i.consume_key(egui::Modifiers::NONE, Key::Tab)
            || i.consume_key(egui::Modifiers::NONE, Key::ArrowRight)
            || i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
        let previous = i.consume_key(egui::Modifiers::SHIFT, Key::Tab)
            || i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)
            || i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
        let enter = i.consume_key(egui::Modifiers::NONE, Key::Enter);
        (next, previous, enter)
    });
    if next {
        *selected = (*selected + 1) % 3;
    }
    if previous {
        *selected = (*selected + 2) % 3;
    }
    ui.set_width(450.0);
    ui.label(egui::RichText::new(t("You have reached the last image in this folder.")).strong().size(17.0));
    ui.label(t("Return to the first image or open another image?"));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        for (n, label) in ["Restart", "Open another image", "Cancel"].iter().enumerate() {
            let button = ui.button(t(label));
            if *selected == n {
                button.request_focus();
            }
            if button.clicked() || (enter && *selected == n) {
                outcome = Outcome::Close;
                match n {
                    0 => {
                        app.document.index = 0;
                        app.request_load(app.document.files[0].clone());
                        app.slideshow.last_advance = Instant::now();
                    }
                    1 => app.choose_open(),
                    _ => {}
                }
            }
        }
    });
    ui.small(t("Tab or arrows: select · Enter: confirm · Esc: cancel"));
    outcome
}

/// Confirms moving the current file to the recycle bin or deleting it permanently.
pub(super) fn show_delete(app: &mut App, ui: &mut egui::Ui, state: &mut Delete) -> Outcome {
    let Delete { permanent, cancel_selected } = state;
    let ctx = &ui.ctx().clone();
    let mut outcome = Outcome::Keep;
    // Own the two-button keyboard cycle so Tab never escapes this dialog.
    let (tab, enter) = ctx.input_mut(|i| {
        let tab =
            i.consume_key(egui::Modifiers::NONE, Key::Tab) || i.consume_key(egui::Modifiers::SHIFT, Key::Tab);
        let enter = i.consume_key(egui::Modifiers::NONE, Key::Enter);
        (tab, enter)
    });
    if tab {
        *cancel_selected = !*cancel_selected;
    }
    ui.set_width(440.0);
    ui.label(
        egui::RichText::new(t(if *permanent {
            "Permanently delete this file?"
        } else {
            "Move this file to the recycle bin?"
        }))
        .size(18.0)
        .strong(),
    );
    if let Some(p) = &app.document.path {
        dialog_file(ui, p);
    }
    ui.add_space(4.0);
    ui.separator();
    ui.horizontal(|ui| {
        let mut button =
            egui::Button::new(t(if *permanent { "Delete permanently" } else { "Move to recycle bin" }));
        if *permanent {
            button = button.fill(Color32::from_rgb(150, 42, 42));
        }
        let confirm = ui.add(button);
        if !*cancel_selected {
            confirm.request_focus();
        }
        if confirm.clicked() || (enter && !*cancel_selected) {
            app.delete(*permanent);
            outcome = Outcome::Close;
        }
        let cancel = ui.button(t("Cancel"));
        if *cancel_selected {
            cancel.request_focus();
        }
        if cancel.clicked() || (enter && *cancel_selected) {
            outcome = Outcome::Close;
        }
    });
    ui.small(t("Enter: confirm choice · Tab: switch · Esc: cancel"));
    outcome
}
