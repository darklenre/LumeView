//! Small widgets shared by dialogs, menus, the toolbar and the status bar.

use crate::{i18n::t, icons, shortcuts};
use eframe::egui::{self, Color32, Key, Sense, Stroke, Vec2};

pub(crate) fn dialog_header(ui: &mut egui::Ui, title: &str) -> bool {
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

pub(crate) fn human_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
pub(crate) fn tool_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    icons::tool_button(ui, label, enabled)
}

pub(crate) fn dialog_file(ui: &mut egui::Ui, path: &std::path::Path) {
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

pub(crate) fn key_number(k: Key) -> Option<usize> {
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
pub(crate) fn item(ui: &mut egui::Ui, label: &str, shortcut: &str) -> bool {
    let clicked =
        ui.add(egui::Button::new(t(label)).shortcut_text(shortcuts::current_label(shortcut))).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}
