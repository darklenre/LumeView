use eframe::egui;
/// Color button that opens the system color dialog where the platform has one, egui's color picker
/// otherwise.
pub fn color_button(ui: &mut egui::Ui, label: &str, color: &mut [u8; 3]) {
    color_control(ui, label, color, false);
}
/// Compact swatch with a separate label, retaining the common color dialog.
pub fn color_swatch(ui: &mut egui::Ui, label: &str, color: &mut [u8; 3]) {
    color_control(ui, label, color, true);
}
fn color_control(ui: &mut egui::Ui, label: &str, color: &mut [u8; 3], swatch: bool) {
    ui.horizontal(|ui| {
        if !crate::platform::NATIVE_COLOR_DIALOG {
            let response = ui.color_edit_button_srgb(color);
            copy_paste_menu(&response, color);
            if !label.is_empty() {
                ui.label(label);
            }
            return;
        }
        let preview = egui::Color32::from_rgb(color[0], color[1], color[2]);
        let text = if color.iter().map(|v| *v as u16).sum::<u16>() > 384 {
            egui::Color32::BLACK
        } else {
            egui::Color32::WHITE
        };
        let response = if swatch {
            let accessible_label = if label.is_empty() { crate::i18n::t("Color") } else { label.to_owned() };
            let response = ui.add_sized(
                [22.0, 22.0],
                egui::Button::new("")
                    .fill(preview)
                    .stroke(egui::Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.fg_stroke.color)),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &accessible_label)
            });
            if !label.is_empty() {
                ui.label(label);
            }
            response.on_hover_text(accessible_label)
        } else {
            ui.add(egui::Button::new(egui::RichText::new(label).color(text)).fill(preview))
        };
        copy_paste_menu(&response, color);
        if response.clicked() {
            if let Some(chosen) = crate::platform::pick_color(*color) {
                *color = chosen;
            }
        }
    });
}

/// A right-click menu on a colour control that copies the colour as `#RRGGBB` or pastes one
/// from the clipboard.
fn copy_paste_menu(response: &egui::Response, color: &mut [u8; 3]) {
    response.context_menu(|ui| {
        let hex = format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]);
        if ui.button(format!("{} {hex}", crate::i18n::t("Copy color"))).clicked() {
            ui.ctx().copy_text(hex);
            ui.close_menu();
        }
        if ui.button(crate::i18n::t("Paste color")).clicked() {
            if let Some(pasted) = arboard::Clipboard::new()
                .and_then(|mut c| c.get_text())
                .ok()
                .and_then(|text| parse_color(&text))
            {
                *color = pasted;
            }
            ui.close_menu();
        }
    });
}

/// A colour written as `#RRGGBB`, `RRGGBB`, `#RGB` or `r, g, b`.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    if let Some(parts) = text.split(',').map(|p| p.trim().parse::<u8>().ok()).collect::<Option<Vec<_>>>() {
        return <[u8; 3]>::try_from(parts).ok();
    }
    let hex = text.trim_start_matches('#');
    let digit = |i: usize, len: usize| u8::from_str_radix(&hex[i..i + len], 16).ok();
    match hex.len() {
        6 if hex.is_ascii() => Some([digit(0, 2)?, digit(2, 2)?, digit(4, 2)?]),
        3 if hex.is_ascii() => Some([digit(0, 1)? * 17, digit(1, 1)? * 17, digit(2, 1)? * 17]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_parse_from_hex_and_triplets() {
        assert_eq!(parse_color("#FF8000"), Some([255, 128, 0]));
        assert_eq!(parse_color(" 0a0b0c "), Some([10, 11, 12]));
        assert_eq!(parse_color("#f80"), Some([255, 136, 0]));
        assert_eq!(parse_color("12, 34, 56"), Some([12, 34, 56]));
        for bad in ["", "#12345", "1,2", "red", "300,0,0", "#GG0000"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }
}
