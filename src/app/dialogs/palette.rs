//! The Palette dialog: the colours of an image with at most 256 of them, each editable, and
//! import or export as a JASC palette file.

use super::Outcome;
use crate::{app::App, colors, error::Error, i18n::t};
use eframe::egui;

/// State of the Palette dialog.
pub(crate) struct Palette {
    /// Each colour of the image and the colour it becomes.
    colors: Vec<([u8; 3], [u8; 3])>,
}

impl Palette {
    /// The palette of `image`, or `None` when it has more than 256 colours.
    pub(crate) fn new(image: &image::RgbaImage) -> Option<Self> {
        let colors = colors::palette(image, 256)?;
        Some(Self { colors: colors.into_iter().map(|c| (c, c)).collect() })
    }
}

/// Shows the colour grid; Apply replaces each changed colour in the image.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui, state: &mut Palette) -> Outcome {
    ui.set_width(460.0);
    ui.label(format!("{}: {}", t("Colors"), state.colors.len()));
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        egui::Grid::new("palette-grid").spacing([4.0, 4.0]).show(ui, |ui| {
            for (index, (_, new)) in state.colors.iter_mut().enumerate() {
                ui.color_edit_button_srgb(new);
                if index % 16 == 15 {
                    ui.end_row();
                }
            }
        });
    });
    let mut imported = false;
    ui.horizontal(|ui| {
        if ui.button(t("Export palette")).clicked() {
            if let Some(path) = crate::platform::file_dialog()
                .set_file_name("palette.pal")
                .add_filter("JASC-PAL", &["pal"])
                .save_file()
            {
                let palette: Vec<[u8; 3]> = state.colors.iter().map(|(_, new)| *new).collect();
                if let Err(error) = std::fs::write(&path, colors::jasc_palette(&palette)) {
                    app.fail(Error::from(error));
                }
            }
        }
        if ui.button(t("Import palette")).clicked() {
            if let Some(path) = crate::platform::file_dialog().add_filter("JASC-PAL", &["pal"]).pick_file() {
                match std::fs::read_to_string(&path).ok().and_then(|text| colors::parse_jasc_palette(&text)) {
                    Some(palette) => {
                        app.start_pixel_edit(move |image| Ok(colors::remap(image, &palette)));
                        imported = true;
                    }
                    None => app.fail(Error::Message("This is not a JASC palette file.")),
                }
            }
        }
    });
    if imported {
        return Outcome::Close;
    }
    if ui.button(t("Apply")).clicked() {
        let changes: Vec<([u8; 3], [u8; 3])> =
            state.colors.iter().copied().filter(|(old, new)| old != new).collect();
        if !changes.is_empty() {
            app.start_pixel_edit(move |image| Ok(colors::replace_exact(image, &changes)));
        }
        return Outcome::Close;
    }
    Outcome::Keep
}
