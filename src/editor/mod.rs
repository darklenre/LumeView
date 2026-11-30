//! Paint panel state: the active tool, brush and shape settings, the crop ratio fields, the floating
//! selection and the requests the panel hands to the app.

mod brush;
mod panel;
mod selection;

pub use selection::Floating;
pub(crate) use selection::{CanvasBackdrop, ImagePlacement};

use crate::paint::Tool;
use eframe::egui::{self, Pos2};
use image::RgbaImage;

pub enum CropRatioRequest {
    Set(Option<f32>),
    Invert,
}

#[derive(Default)]
pub struct Editor {
    pub enabled: bool,
    sizing: Option<(Pos2, f32, f32)>,
    pub suppress_context: bool,
    pub text: Option<crate::text_layer::TextLayer>,
    pub text_requested: bool,
    pub crop_requested: bool,
    pub crop_ratio_requested: Option<CropRatioRequest>,
    crop_ratio: Option<f32>,
    crop_dimensions: (u32, u32),
    crop_width: String,
    crop_height: String,
    pub floating: Option<Floating>,
    pub selection_action: Option<bool>,
    pub tool: Tool,
    shape_tool: Option<Tool>,
    retouch_tool: Option<Tool>,
    pub diameter: f32,
    pub hardness: f32,
    pub color: [u8; 3],
    pub fill_color: [u8; 3],
    pub tolerance: u8,
    pub filled: bool,
    pub clone_origin: Option<[f32; 2]>,
    pub clone_image: Option<std::sync::Weak<RgbaImage>>,
    pub clone_offset: Option<[f32; 2]>,
    pub constraint_anchor: Option<[f32; 2]>,
    pub constraint_axis: Option<bool>,
    pub pixels: Option<RgbaImage>,
    pub texture: Option<egui::TextureHandle>,
    pub start: Option<[f32; 2]>,
    pub last: Option<[f32; 2]>,
    pub path: Vec<[f32; 2]>,
    pub heal_preview: crate::heal_preview::Preview,
}
impl Editor {
    pub fn new() -> Self {
        Self { diameter: 32.0, hardness: 0.8, color: [255, 0, 0], fill_color: [255; 3], ..Self::default() }
    }
    pub fn pending(&self) -> bool {
        self.floating.is_some() || self.text.is_some()
    }
    pub fn select_tool(&mut self, tool: Tool) {
        self.tool = tool;
        if is_shape(tool) {
            self.shape_tool = Some(tool);
        }
        if matches!(tool, Tool::Heal | Tool::Remove) {
            self.retouch_tool = Some(tool);
        }
        if tool == Tool::Text {
            self.text_requested = true;
        }
        if tool == Tool::Crop {
            self.crop_requested = true;
        }
    }
    pub fn shortcut_tool(&self, key: egui::Key, modifiers: egui::Modifiers) -> Option<Tool> {
        if modifiers.ctrl || modifiers.command || modifiers.alt {
            return None;
        }
        if key == egui::Key::J {
            let current = self.retouch_tool.unwrap_or(Tool::Heal);
            return Some(if modifiers.shift {
                if current == Tool::Heal {
                    Tool::Remove
                } else {
                    Tool::Heal
                }
            } else {
                current
            });
        }
        if key == egui::Key::U {
            let current =
                if is_shape(self.tool) { self.tool } else { self.shape_tool.unwrap_or(Tool::Rectangle) };
            return Some(if modifiers.shift {
                match current {
                    Tool::Rectangle => Tool::Ellipse,
                    Tool::Ellipse => Tool::Line,
                    Tool::Line => Tool::Arrow,
                    _ => Tool::Rectangle,
                }
            } else {
                current
            });
        }
        if modifiers.shift {
            return None;
        }
        match key {
            egui::Key::B => Some(Tool::Brush),
            egui::Key::H => Some(Tool::Hand),
            egui::Key::S => Some(Tool::Clone),
            egui::Key::I => Some(Tool::Eyedropper),
            egui::Key::G => Some(Tool::Bucket),
            egui::Key::M | egui::Key::V => Some(Tool::Select),
            egui::Key::C => Some(Tool::Crop),
            egui::Key::T => Some(Tool::Text),
            _ => None,
        }
    }
    pub fn reset_gesture(&mut self) {
        self.heal_preview.clear();
        self.constraint_anchor = None;
        self.constraint_axis = None;
        self.start = None;
        self.last = None;
        self.path.clear();
        self.texture = None;
        self.pixels = None;
    }
}

fn is_shape(tool: Tool) -> bool {
    matches!(tool, Tool::Rectangle | Tool::Ellipse | Tool::Line | Tool::Arrow)
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    #[test]
    fn tool_keys_leave_modified_shortcuts_intact() {
        let editor = Editor::new();
        for (key, tool) in [
            (egui::Key::B, Tool::Brush),
            (egui::Key::H, Tool::Hand),
            (egui::Key::J, Tool::Heal),
            (egui::Key::U, Tool::Rectangle),
            (egui::Key::S, Tool::Clone),
            (egui::Key::I, Tool::Eyedropper),
            (egui::Key::G, Tool::Bucket),
            (egui::Key::M, Tool::Select),
            (egui::Key::V, Tool::Select),
            (egui::Key::C, Tool::Crop),
            (egui::Key::T, Tool::Text),
        ] {
            assert!(editor.shortcut_tool(key, egui::Modifiers::NONE) == Some(tool));
            for modifiers in [egui::Modifiers::CTRL, egui::Modifiers::ALT, egui::Modifiers::COMMAND] {
                assert!(editor.shortcut_tool(key, modifiers).is_none());
            }
            if !matches!(key, egui::Key::U | egui::Key::J) {
                assert!(editor.shortcut_tool(key, egui::Modifiers::SHIFT).is_none());
            }
        }
    }
    #[test]
    fn retouch_shortcut_cycles_and_remembers_the_remove_tool() {
        let mut editor = Editor::new();
        assert!(editor.shortcut_tool(egui::Key::J, egui::Modifiers::SHIFT) == Some(Tool::Remove));
        editor.select_tool(Tool::Remove);
        editor.select_tool(Tool::Brush);
        assert!(editor.shortcut_tool(egui::Key::J, egui::Modifiers::NONE) == Some(Tool::Remove));
        assert!(editor.shortcut_tool(egui::Key::J, egui::Modifiers::SHIFT) == Some(Tool::Heal));
    }
    #[test]
    fn shape_cycle_remembers_the_last_shape_and_requests_match_buttons() {
        let mut editor = Editor::new();
        editor.select_tool(Tool::Rectangle);
        for expected in [Tool::Ellipse, Tool::Line, Tool::Arrow, Tool::Rectangle] {
            let tool = editor.shortcut_tool(egui::Key::U, egui::Modifiers::SHIFT).unwrap();
            assert!(tool == expected);
            editor.select_tool(tool);
        }
        editor.select_tool(Tool::Arrow);
        editor.select_tool(Tool::Brush);
        assert!(editor.shortcut_tool(egui::Key::U, egui::Modifiers::NONE) == Some(Tool::Arrow));
        editor.select_tool(Tool::Crop);
        assert!(editor.crop_requested);
        editor.select_tool(Tool::Text);
        assert!(editor.text_requested);
    }
}
