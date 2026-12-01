use crate::{backend, error::Error, i18n::t, preferences};
use eframe::egui;
use image::RgbaImage;

pub struct Dialog {
    original: (u32, u32),
    width: String,
    height: String,
    relative: bool,
    anchor: [usize; 2],
    transparent: bool,
    color: [u8; 3],
    blurred: bool,
}

pub struct Change {
    size: (u32, u32),
    anchor: [usize; 2],
    fill: [u8; 4],
    /// Fill the new area with a blurred copy of the image stretched over the whole canvas.
    blurred: bool,
}

pub enum Action {
    Apply(Change),
    Cancel,
}

impl Dialog {
    pub fn new(original: (u32, u32)) -> Self {
        Self {
            original,
            width: original.0.to_string(),
            height: original.1.to_string(),
            relative: false,
            anchor: [1, 1],
            transparent: true,
            color: [255; 3],
            blurred: false,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.set_width(380.0);
        let (width, height) = self.original;
        ui.label(format!("{} · {width} × {height} px", t("Current size")));

        let previous = self.dimensions().unwrap_or(self.original);
        if ui.checkbox(&mut self.relative, t("Relative to current size")).changed() {
            let base = if self.relative { self.original } else { (0, 0) };
            self.width = (i64::from(previous.0) - i64::from(base.0)).to_string();
            self.height = (i64::from(previous.1) - i64::from(base.1)).to_string();
        }
        ui.horizontal(|ui| {
            ui.label(t("Width"));
            ui.add(egui::TextEdit::singleline(&mut self.width).desired_width(64.0));
            ui.label(t("Height"));
            ui.add(egui::TextEdit::singleline(&mut self.height).desired_width(64.0));
            ui.label("px");
        });

        let size = self.dimensions();
        let direction = anchor_directions(self.original, size.unwrap_or(self.original));
        ui.separator();
        ui.label(t("Anchor"));
        egui::Grid::new("canvas_size_anchor").spacing([2.0, 2.0]).show(ui, |ui| {
            let columns = ["Left", "Center", "Right"];
            let rows = ["Top", "Middle", "Bottom"];
            for (y, row) in rows.into_iter().enumerate() {
                for (x, column) in columns.into_iter().enumerate() {
                    let position = format!("{} · {}", t(row), t(column));
                    let selected = self.anchor == [x, y];
                    let response = ui.add_sized([30.0, 30.0], egui::Button::new("").selected(selected));
                    let center = response.rect.center();
                    let color = ui.style().interact_selectable(&response, selected).fg_stroke.color;
                    if [x, y] == [1, 1] {
                        ui.painter().circle_filled(center, 4.5, color);
                    } else {
                        let vector =
                            egui::vec2((x as f32 - 1.0) * direction.x, (y as f32 - 1.0) * direction.y);
                        let half = vector.normalized() * 8.0;
                        ui.painter().arrow(center - half, half * 2.0, egui::Stroke::new(1.5_f32, color));
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            selected,
                            &position,
                        )
                    });
                    if response.on_hover_text(position).clicked() {
                        self.anchor = [x, y];
                    }
                }
                ui.end_row();
            }
        });

        if size.is_some_and(|(w, h)| w > width || h > height) {
            ui.separator();
            ui.checkbox(&mut self.blurred, t("Fill with a blurred copy of the image"));
            if !self.blurred {
                ui.checkbox(&mut self.transparent, t("Transparent fill"));
                if !self.transparent {
                    preferences::color_swatch(ui, &t("Border color"), &mut self.color);
                }
            }
        }
        if size.is_some_and(|(w, h)| w < width || h < height) {
            ui.small(t("Areas outside the new canvas will be cropped."));
        }
        if size.is_none() {
            ui.small(t("Use dimensions from 1 to 30,000 px and up to 100 megapixels."));
        }
        let size = size.filter(|&size| size != self.original);
        ui.separator();
        // A row one button high: a right-to-left layout over the remaining space would make the
        // auto-sized window grow every frame.
        let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let cancel = ui.button(t("Cancel")).clicked();
            let apply = ui.add_enabled(size.is_some(), egui::Button::new(t("Apply"))).clicked();
            if cancel {
                return Some(Action::Cancel);
            }
            let size = size.filter(|_| apply)?;
            let [r, g, b] = self.color;
            Some(Action::Apply(Change {
                size,
                anchor: self.anchor,
                fill: if self.transparent { [0; 4] } else { [r, g, b, 255] },
                blurred: self.blurred,
            }))
        })
        .inner
    }

    fn dimensions(&self) -> Option<(u32, u32)> {
        let dimension = |text: &str, original: u32| {
            let value = text.trim().parse::<i64>().ok()?;
            let base = if self.relative { i64::from(original) } else { 0 };
            let size = value.checked_add(base)?;
            (1..=30_000).contains(&size).then_some(size as u32)
        };
        let width = dimension(&self.width, self.original.0)?;
        let height = dimension(&self.height, self.original.1)?;
        (u64::from(width) * u64::from(height) <= 100_000_000).then_some((width, height))
    }
}

fn anchor_directions(original: (u32, u32), size: (u32, u32)) -> egui::Vec2 {
    let (width, height) = size;
    let shrinks_only = size != original && width <= original.0 && height <= original.1;
    egui::vec2(
        if shrinks_only || width < original.0 { -1.0 } else { 1.0 },
        if shrinks_only || height < original.1 { -1.0 } else { 1.0 },
    )
}

impl Change {
    pub fn apply(self, source: &RgbaImage) -> backend::Result<RgbaImage> {
        let (width, height) = self.size;
        let (source_width, source_height) = source.dimensions();
        let (sx, dx, columns) = overlap(source_width, width, self.anchor[0]);
        let (sy, dy, rows) = overlap(source_height, height, self.anchor[1]);
        let len = width as usize * height as usize * 4;
        let mut data = Vec::new();
        data.try_reserve_exact(len)
            .map_err(|_| Error::Message("Could not allocate memory for the new canvas."))?;
        data.resize(len, 0);
        if self.blurred && (width > source_width || height > source_height) {
            let cover = image::imageops::resize(source, width, height, image::imageops::FilterType::Triangle);
            let sigma = width.max(height) as f32 / 40.0;
            data.copy_from_slice(crate::filters::blur(&cover, sigma).as_raw());
        } else if self.fill != [0; 4] {
            for pixel in data.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&self.fill);
            }
        }
        let source_stride = source_width as usize * 4;
        let dest_stride = width as usize * 4;
        let row_bytes = columns * 4;
        for row in 0..rows {
            let src = (sy + row) * source_stride + sx * 4;
            let dst = (dy + row) * dest_stride + dx * 4;
            data[dst..dst + row_bytes].copy_from_slice(&source.as_raw()[src..src + row_bytes]);
        }
        Ok(RgbaImage::from_raw(width, height, data).expect("canvas buffer matches its dimensions"))
    }
}

fn overlap(source: u32, dest: u32, anchor: usize) -> (usize, usize, usize) {
    let gap = source.abs_diff(dest) as usize;
    let offset = match anchor {
        0 => 0,
        1 => gap / 2,
        _ => gap,
    };
    let (src, dst) = if source > dest { (offset, 0) } else { (0, offset) };
    (src, dst, source.min(dest) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn anchor_arrows_point_inward_for_reduction() {
        let original = (20, 30);
        assert_eq!(anchor_directions(original, original), egui::vec2(1.0, 1.0));
        assert_eq!(anchor_directions(original, (22, 35)), egui::vec2(1.0, 1.0));
        assert_eq!(anchor_directions(original, (19, 30)), egui::vec2(-1.0, -1.0));
        assert_eq!(anchor_directions(original, (19, 35)), egui::vec2(-1.0, 1.0));
    }

    #[test]
    fn grows_and_crops_on_independent_axes_without_compositing_pixels() {
        let source = RgbaImage::from_fn(2, 3, |x, y| Rgba([x as u8, y as u8, 42, 0]));
        let result = Change { size: (4, 2), anchor: [2, 2], fill: [100, 50, 20, 255], blurred: false }
            .apply(&source)
            .unwrap();
        assert_eq!(result.dimensions(), (4, 2));
        assert_eq!(result.get_pixel(1, 0).0, [100, 50, 20, 255]);
        assert_eq!(result.get_pixel(2, 0), source.get_pixel(0, 1));
        assert_eq!(result.get_pixel(3, 1), source.get_pixel(1, 2));
    }

    #[test]
    fn centered_growth_keeps_pixels_and_leaves_transparent_padding() {
        let pixel = Rgba([10, 20, 30, 128]);
        let source = RgbaImage::from_pixel(1, 1, pixel);
        let result =
            Change { size: (4, 3), anchor: [1, 1], fill: [0; 4], blurred: false }.apply(&source).unwrap();
        assert_eq!(*result.get_pixel(1, 1), pixel);
        assert_eq!(result.pixels().filter(|pixel| pixel[3] == 0).count(), 11);
    }

    #[test]
    fn blurred_fill_surrounds_the_image_with_its_own_colours() {
        let source =
            RgbaImage::from_fn(
                4,
                4,
                |x, _| if x < 2 { Rgba([200, 0, 0, 255]) } else { Rgba([0, 0, 200, 255]) },
            );
        let result =
            Change { size: (12, 4), anchor: [1, 1], fill: [0; 4], blurred: true }.apply(&source).unwrap();
        assert_eq!(result.get_pixel(4, 0), source.get_pixel(0, 0));
        assert_eq!(result.get_pixel(0, 2)[3], 255);
        assert!(result.get_pixel(0, 2)[0] > result.get_pixel(0, 2)[2], "left padding takes the left colour");
        assert!(result.get_pixel(11, 2)[2] > result.get_pixel(11, 2)[0]);
    }

    #[test]
    fn relative_sizes_are_validated_before_allocation() {
        let mut dialog = Dialog::new((10, 20));
        dialog.relative = true;
        dialog.width = "+5".into();
        dialog.height = "-10".into();
        assert_eq!(dialog.dimensions(), Some((15, 10)));
        dialog.height = "-20".into();
        assert_eq!(dialog.dimensions(), None);
        dialog.width = "10000".into();
        dialog.height = "10000".into();
        assert_eq!(dialog.dimensions(), None);
    }
}
