//! The central canvas: the image, the crop selection, paint input and overlays.

use crate::app::actions::FITS;
use crate::{
    app::{
        dialogs::{Dialog, GoTo},
        ui::widgets::item,
        App,
    },
    i18n::{self, t},
    model::{self, Crop, Fit},
    paint,
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

impl App {
    pub(crate) fn canvas(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(
                self.settings.screen_color[0],
                self.settings.screen_color[1],
                self.settings.screen_color[2],
            )))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                self.view.canvas = rect;
                let response = ui.allocate_rect(
                    rect,
                    if self.document.loading.is_none() { Sense::click_and_drag() } else { Sense::hover() },
                );
                let editing = self.edits.editor.enabled
                    && !self.chrome.fullscreen
                    && self.edits.editor.tool != paint::Tool::Crop;
                let display_image = self.document.image.clone();
                if let (Some(im), Some(texture)) = (&display_image, &self.document.texture) {
                    let source_dimensions = im.dimensions();
                    let (w, h) = self.view.rotation.dimensions(source_dimensions);
                    let mut view_selection =
                        self.edits.selection.map(|c| self.view.rotation.crop(c, source_dimensions));
                    let mut view_ratio =
                        self.edits.ratio.map(|r| if self.view.rotation.swapped() { 1.0 / r } else { r });
                    let (sx, sy) = model::display_scale(
                        self.view.fit,
                        (w, h),
                        (rect.width(), rect.height()),
                        self.view.zoom,
                        self.view.pixel_ratio,
                    );
                    let size = Vec2::new(w as f32 * sx, h as f32 * sy);
                    let limit = Vec2::new(
                        ((size.x - rect.width()) / 2.0).max(0.0),
                        ((size.y - rect.height()) / 2.0).max(0.0),
                    );
                    if self.view.align {
                        let (x, y) = model::initial_pan(
                            (size.x, size.y),
                            (rect.width(), rect.height()),
                            self.settings.zoom_top_left,
                            self.view.fit,
                        );
                        self.view.pan = Vec2::new(x, y);
                        self.view.align = false;
                    }
                    if editing
                        && self.edits.editor.tool == paint::Tool::Hand
                        && !self.background.busy
                        && self.document.loading.is_none()
                        && self.feedback.dialog.is_none()
                        && self.feedback.error.is_none()
                        && response.dragged_by(egui::PointerButton::Primary)
                    {
                        self.view.pan += ctx.input(|i| i.pointer.delta());
                    }
                    self.view.pan.x = self.view.pan.x.clamp(-limit.x, limit.x);
                    self.view.pan.y = self.view.pan.y.clamp(-limit.y, limit.y);
                    let shown = Rect::from_center_size(rect.center() + self.view.pan, size);
                    let shown = Rect::from_min_size(
                        Pos2::new(
                            (shown.min.x * ctx.pixels_per_point()).round() / ctx.pixels_per_point(),
                            (shown.min.y * ctx.pixels_per_point()).round() / ctx.pixels_per_point(),
                        ),
                        shown.size(),
                    );
                    self.view.shown = shown;
                    if self.settings.checkerboard && self.document.has_alpha {
                        ui.painter().image(
                            self.checker_texture.id(),
                            shown,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(size.x / 32.0, size.y / 32.0)),
                            Color32::WHITE,
                        );
                    }
                    let source_shown = if self.view.rotation.swapped() {
                        Rect::from_center_size(shown.center(), Vec2::new(size.y, size.x))
                    } else {
                        shown
                    };
                    let preview_scale = texture.size()[0] as f32 / source_dimensions.0 as f32;
                    let settled = self.document.loading.is_none()
                        && self.last_navigation.elapsed() >= Duration::from_millis(150);
                    if self.last_navigation.elapsed() < Duration::from_millis(150) {
                        ctx.request_repaint_after(
                            Duration::from_millis(150).saturating_sub(self.last_navigation.elapsed()),
                        );
                    }
                    if self.edits.editor.texture.is_none()
                        && self.document.loading.is_none()
                        && ((settled && self.view.fit == Fit::Large && sx * ctx.pixels_per_point() < 0.999)
                            || sx * ctx.pixels_per_point() > preview_scale * 1.01
                            || sy * ctx.pixels_per_point()
                                > texture.size()[1] as f32 / source_dimensions.1 as f32 * 1.01)
                    {
                        self.tiles.draw(
                            ctx,
                            ui.painter(),
                            im.clone(),
                            source_shown,
                            rect,
                            texture.id(),
                            self.view.rotation,
                        );
                    } else {
                        self.view.rotation.paint(
                            ui.painter(),
                            self.edits.editor.texture.as_ref().unwrap_or(texture).id(),
                            source_shown,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            shown.center(),
                        );
                    }
                    if !editing && response.clicked_by(egui::PointerButton::Primary) {
                        if let (Some(crop), Some(pointer)) = (view_selection, response.interact_pointer_pos())
                        {
                            let selection_rect = Rect::from_min_size(
                                shown.min + Vec2::new(crop.x as f32 * sx, crop.y as f32 * sy),
                                Vec2::new(crop.w as f32 * sx, crop.h as f32 * sy),
                            );
                            // Keep the resize handles clickable just outside the border.
                            if !selection_rect.expand(10.0).contains(pointer) {
                                view_selection = None;
                                self.edits.lossless = false;
                                self.edits.drag_start = None;
                            }
                        }
                    }
                    let mut free_selection_started = false;
                    if !editing
                        && !self.chrome.fullscreen
                        && !self.background.busy
                        && self.document.loading.is_none()
                        && matches!(self.view.fit, Fit::Large | Fit::All)
                        && response.drag_started_by(egui::PointerButton::Primary)
                    {
                        if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
                            let touches_selection = view_selection.is_some_and(|crop| {
                                Rect::from_min_size(
                                    shown.min + Vec2::new(crop.x as f32 * sx, crop.y as f32 * sy),
                                    Vec2::new(crop.w as f32 * sx, crop.h as f32 * sy),
                                )
                                .expand(14.0)
                                .contains(origin)
                            });
                            if shown.contains(origin) && !touches_selection {
                                let crop = Crop {
                                    x: ((origin.x - shown.min.x) / sx)
                                        .floor()
                                        .clamp(0.0, w.saturating_sub(1) as f32)
                                        as u32,
                                    y: ((origin.y - shown.min.y) / sy)
                                        .floor()
                                        .clamp(0.0, h.saturating_sub(1) as f32)
                                        as u32,
                                    w: 1,
                                    h: 1,
                                };
                                if !(self.edits.editor.enabled && self.edits.editor.tool == paint::Tool::Crop)
                                {
                                    view_ratio = None;
                                }
                                self.edits.lossless = false;
                                view_selection = Some(crop);
                                self.edits.drag_start = Some((origin, crop, 0));
                                free_selection_started = true;
                            }
                        }
                    }
                    if !editing {
                        if let Some(c) = view_selection {
                            let sel = Rect::from_min_size(
                                shown.min + Vec2::new(c.x as f32 * sx, c.y as f32 * sy),
                                Vec2::new(c.w as f32 * sx, c.h as f32 * sy),
                            );
                            let dark = Color32::from_black_alpha(145);
                            for r in [
                                Rect::from_min_max(shown.min, Pos2::new(shown.max.x, sel.min.y)),
                                Rect::from_min_max(Pos2::new(shown.min.x, sel.max.y), shown.max),
                                Rect::from_min_max(
                                    Pos2::new(shown.min.x, sel.min.y),
                                    Pos2::new(sel.min.x, sel.max.y),
                                ),
                                Rect::from_min_max(
                                    Pos2::new(sel.max.x, sel.min.y),
                                    Pos2::new(shown.max.x, sel.max.y),
                                ),
                            ] {
                                ui.painter().rect_filled(r, 0.0, dark);
                            }
                            ui.painter().rect_stroke(
                                sel,
                                0.0,
                                Stroke::new(1.0_f32, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                            for fraction in [1.0 / 3.0, 2.0 / 3.0] {
                                let x = sel.left() + sel.width() * fraction;
                                let y = sel.top() + sel.height() * fraction;
                                for line in [
                                    [Pos2::new(x, sel.top()), Pos2::new(x, sel.bottom())],
                                    [Pos2::new(sel.left(), y), Pos2::new(sel.right(), y)],
                                ] {
                                    ui.painter().line_segment(
                                        line,
                                        Stroke::new(2.0_f32, Color32::from_black_alpha(120)),
                                    );
                                    ui.painter().line_segment(
                                        line,
                                        Stroke::new(1.0_f32, Color32::from_white_alpha(180)),
                                    );
                                }
                            }
                            let handle = (sel.width().min(sel.height()) * 0.12).clamp(8.0, 24.0);
                            for (pos, dx, dy) in [
                                (sel.left_top(), 1.0, 1.0),
                                (sel.right_top(), -1.0, 1.0),
                                (sel.left_bottom(), 1.0, -1.0),
                                (sel.right_bottom(), -1.0, -1.0),
                            ] {
                                let points = vec![
                                    pos + Vec2::new(dx * handle, 0.0),
                                    pos,
                                    pos + Vec2::new(0.0, dy * handle),
                                ];
                                ui.painter().add(egui::Shape::line(
                                    points.clone(),
                                    Stroke::new(7.0_f32, Color32::from_black_alpha(150)),
                                ));
                                ui.painter()
                                    .add(egui::Shape::line(points, Stroke::new(5.0_f32, Color32::WHITE)));
                            }
                            for (pos, horizontal) in [
                                (sel.center_top(), true),
                                (sel.center_bottom(), true),
                                (sel.left_center(), false),
                                (sel.right_center(), false),
                            ] {
                                let d =
                                    if horizontal { Vec2::new(handle, 0.0) } else { Vec2::new(0.0, handle) };
                                ui.painter().line_segment(
                                    [pos - d, pos + d],
                                    Stroke::new(7.0_f32, Color32::from_black_alpha(150)),
                                );
                                ui.painter()
                                    .line_segment([pos - d, pos + d], Stroke::new(5.0_f32, Color32::WHITE));
                            }
                            let actual = c.w as f32 / c.h as f32;
                            let label = format!(
                                "{} × {}{}",
                                c.w,
                                c.h,
                                if self.edits.lossless {
                                    format!(" · JPEG sem perdas · proporção {actual:.4}")
                                } else {
                                    String::new()
                                }
                            );
                            let label = t(&label);
                            let pos = sel.min + Vec2::new(6.0, 6.0);
                            let font = egui::FontId::monospace(14.0);
                            for offset in [
                                Vec2::new(-1.0, 0.0),
                                Vec2::new(1.0, 0.0),
                                Vec2::new(0.0, -1.0),
                                Vec2::new(0.0, 1.0),
                            ] {
                                ui.painter().text(
                                    pos + offset,
                                    egui::Align2::LEFT_TOP,
                                    &label,
                                    font.clone(),
                                    Color32::BLACK,
                                );
                            }
                            ui.painter().text(pos, egui::Align2::LEFT_TOP, label, font, Color32::WHITE);
                            if response.drag_started_by(egui::PointerButton::Primary)
                                && !free_selection_started
                            {
                                if let Some(p) = response.interact_pointer_pos() {
                                    let corner = [
                                        sel.left_top(),
                                        sel.right_top(),
                                        sel.left_bottom(),
                                        sel.right_bottom(),
                                    ]
                                    .iter()
                                    .position(|q| q.distance(p) < 14.0);
                                    let edge = if p.y >= sel.top() - 10.0
                                        && p.y <= sel.bottom() + 10.0
                                        && (p.x - sel.left()).abs() < 10.0
                                    {
                                        Some(6)
                                    } else if p.y >= sel.top() - 10.0
                                        && p.y <= sel.bottom() + 10.0
                                        && (p.x - sel.right()).abs() < 10.0
                                    {
                                        Some(7)
                                    } else if p.x >= sel.left() - 10.0
                                        && p.x <= sel.right() + 10.0
                                        && (p.y - sel.top()).abs() < 10.0
                                    {
                                        Some(8)
                                    } else if p.x >= sel.left() - 10.0
                                        && p.x <= sel.right() + 10.0
                                        && (p.y - sel.bottom()).abs() < 10.0
                                    {
                                        Some(9)
                                    } else {
                                        None
                                    };
                                    self.edits.drag_start = Some((
                                        p,
                                        c,
                                        corner.map(|n| n as u8 + 2).or(edge).unwrap_or(if sel.contains(p) {
                                            1
                                        } else {
                                            0
                                        }),
                                    ));
                                }
                            }
                            if response.dragged_by(egui::PointerButton::Primary) {
                                if let (Some((start, original, kind)), Some(p)) =
                                    (self.edits.drag_start, response.interact_pointer_pos())
                                {
                                    let dx = ((p.x - start.x) / sx).round() as i64;
                                    let dy = ((p.y - start.y) / sy).round() as i64;
                                    let mut c = original;
                                    if kind == 1 {
                                        c.x = (original.x as i64 + dx).clamp(0, (w - c.w) as i64) as u32;
                                        c.y = (original.y as i64 + dy).clamp(0, (h - c.h) as i64) as u32;
                                    } else if (2..=9).contains(&kind) && ctx.input(|i| i.modifiers.alt) {
                                        c = original.resize_centered(kind, dx, dy, w, h, view_ratio);
                                    } else if kind >= 6 {
                                        c = original.resize_side(
                                            kind,
                                            if kind == 6 || kind == 7 { dx } else { dy },
                                            w,
                                            h,
                                            view_ratio,
                                        );
                                    } else {
                                        let anchor = if kind >= 2 {
                                            match kind {
                                                2 => (original.x + original.w, original.y + original.h),
                                                3 => (original.x, original.y + original.h),
                                                4 => (original.x + original.w, original.y),
                                                _ => (original.x, original.y),
                                            }
                                        } else {
                                            (
                                                ((start.x - shown.min.x) / sx).clamp(0.0, w as f32) as u32,
                                                ((start.y - shown.min.y) / sy).clamp(0.0, h as f32) as u32,
                                            )
                                        };
                                        let px = ((p.x - shown.min.x) / sx).clamp(0.0, w as f32) as u32;
                                        let py = ((p.y - shown.min.y) / sy).clamp(0.0, h as f32) as u32;
                                        let mut cw = anchor.0.abs_diff(px).max(1);
                                        let mut ch = anchor.1.abs_diff(py).max(1);
                                        if let Some(r) = view_ratio {
                                            if cw as f32 / ch as f32 > r {
                                                cw = (ch as f32 * r).round().max(1.0) as u32;
                                            } else {
                                                ch = (cw as f32 / r).round().max(1.0) as u32;
                                            }
                                        }
                                        c = Crop {
                                            x: if px < anchor.0 {
                                                anchor.0.saturating_sub(cw)
                                            } else {
                                                anchor.0
                                            },
                                            y: if py < anchor.1 {
                                                anchor.1.saturating_sub(ch)
                                            } else {
                                                anchor.1
                                            },
                                            w: cw,
                                            h: ch,
                                        };
                                    }
                                    view_selection = Some(c);
                                }
                            }
                        } else if response.dragged() {
                            self.view.pan += ctx.input(|i| i.pointer.delta());
                        }
                        if response.drag_stopped() {
                            self.edits.drag_start = None;
                        }
                        self.edits.selection = view_selection
                            .map(|c| self.view.rotation.inverse().crop(c.bounded(w, h), (w, h)));
                        self.edits.ratio =
                            view_ratio.map(|r| if self.view.rotation.swapped() { 1.0 / r } else { r });
                        self.align_selection();
                    }
                    if editing {
                        self.paint_input(ctx, ui, &response, shown, source_shown, sx, sy);
                    }
                    if response.hovered() {
                        let (scroll, modifiers) = ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers));
                        if scroll != 0.0 {
                            match model::wheel_action(self.view.wheel_fit, modifiers.ctrl, modifiers.alt) {
                                model::WheelAction::Zoom => {
                                    if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos()) {
                                        self.zoom_at_pointer(
                                            if scroll > 0.0 { 1.1 } else { 1.0 / 1.1 },
                                            pointer,
                                        );
                                    }
                                }
                                model::WheelAction::Pan => {
                                    self.view.pan.y = (self.view.pan.y + scroll).clamp(-limit.y, limit.y)
                                }
                                model::WheelAction::Navigate => {
                                    if !self.edits.editor.enabled {
                                        self.navigate(if scroll > 0.0 { -1 } else { 1 });
                                    }
                                }
                            }
                        }
                    }
                    if !editing && response.double_clicked() {
                        self.toggle_fullscreen(ctx);
                    }
                    if !(editing && (self.edits.editor.suppress_context || ctx.input(|i| i.modifiers.alt))) {
                        response.context_menu(|ui| {
                            self.menu_visuals(ui);
                            if self.document.loading.is_some() || self.edits.editor.pending() {
                                ui.disable();
                            }
                            if self.chrome.fullscreen {
                                if item(ui, "Sair da tela cheia", "") {
                                    self.toggle_fullscreen(ctx);
                                }
                                ui.menu_button(t("Modo de zoom"), |ui| {
                                    for (label, fit) in FITS {
                                        if item(ui, label, "") {
                                            self.set_fit(fit);
                                        }
                                    }
                                });
                                if item(
                                    ui,
                                    if self.slideshow.active {
                                        "Parar apresentação"
                                    } else {
                                        "Iniciar apresentação"
                                    },
                                    "Ctrl+W",
                                ) {
                                    self.slideshow.active = !self.slideshow.active;
                                    self.slideshow.last_advance = Instant::now();
                                }
                                if item(ui, "Fechar programa", "") {
                                    self.close_program(ctx);
                                }
                                ui.separator();
                                self.view_rotation_menu(ui);
                                ui.add_enabled_ui(!self.document.files.is_empty(), |ui| {
                                    if item(ui, "Ir para imagem", "") {
                                        self.feedback.dialog =
                                            Some(Dialog::GoTo(GoTo { number: String::new(), focus: true }));
                                    }
                                });
                                return;
                            }
                            ui.menu_button(t("Recortar"), |ui| {
                                self.crop_choices(ui, false);
                            });
                            if self.document.jpeg.is_some() {
                                ui.add_enabled_ui(!self.edits.dirty, |ui| {
                                    ui.menu_button(t("Recorte JPEG"), |ui| {
                                        self.crop_choices(ui, true);
                                    });
                                });
                            }
                            if !editing
                                && !self.background.busy
                                && self.edits.selection.is_some()
                                && item(ui, "Inverter proporção", "")
                            {
                                self.invert_crop_ratio();
                            }
                            if item(ui, "Aplicar recorte", "Enter / Ctrl+Y") {
                                self.apply_crop(ctx);
                            }
                            if item(ui, "Copiar", "Ctrl+C") {
                                self.clipboard_copy();
                            }
                            ui.separator();
                            self.view_rotation_menu(ui);
                            ui.add_enabled_ui(!self.document.files.is_empty(), |ui| {
                                if item(ui, "Ir para imagem", "") {
                                    self.feedback.dialog =
                                        Some(Dialog::GoTo(GoTo { number: String::new(), focus: true }));
                                }
                            });
                        });
                    }
                } else if !self.background.busy
                    && self.document.loading.is_none()
                    && self.feedback.error.is_none()
                    && self.feedback.dialog.is_none()
                {
                    egui::Area::new(egui::Id::new("welcome"))
                        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                        .show(ctx, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new("LumeView").size(32.0).color(Color32::WHITE));
                                ui.label(
                                    egui::RichText::new(t(
                                        "Abra uma imagem ou cole da área de transferência.",
                                    ))
                                    .color(Color32::LIGHT_GRAY),
                                );
                                ui.add_space(16.0);
                                ui.horizontal(|ui| {
                                    if ui.button(t("Abrir imagem")).clicked() {
                                        self.choose_open();
                                    }
                                    if ui.button(t("Colar como nova imagem")).clicked() {
                                        self.clipboard_paste(ctx);
                                    }
                                });
                                ui.add_space(12.0);
                                let hint = if self.file_drop {
                                    "Arraste um arquivo para a janela • Ctrl+O abrir • Ctrl+V colar"
                                } else {
                                    "Ctrl+O abrir • Ctrl+V colar"
                                };
                                ui.label(egui::RichText::new(t(hint)).small().color(Color32::GRAY));
                            });
                        });
                }
                if self.chrome.fullscreen && self.settings.show_art_title {
                    let title = self.display_name();
                    let [r, g, b] = self.settings.title_color;
                    let color = Color32::from_rgb(r, g, b);
                    let horizontal = match self.settings.title_alignment {
                        1 => egui::Align::Center,
                        2 => egui::Align::Max,
                        _ => egui::Align::Min,
                    };
                    let vertical = match self.settings.title_position {
                        1 => egui::Align::Center,
                        2 => egui::Align::Max,
                        _ => egui::Align::Min,
                    };
                    let anchor = egui::Align2([horizontal, vertical]);
                    let pos = anchor.pos_in_rect(&rect.shrink(12.0));
                    let font = egui::FontId::proportional(self.settings.title_size.clamp(10.0, 36.0));
                    let galley = ui.painter().layout_no_wrap(title, font, color);
                    let bounds = anchor.anchor_rect(Rect::from_min_size(pos, galley.size()));
                    let alpha = ((100 - self.settings.title_background_transparency.min(100)) as f32 * 2.55)
                        .round() as u8;
                    ui.painter().rect_filled(
                        bounds.expand2(Vec2::new(5.0, 3.0)),
                        2.0,
                        Color32::from_black_alpha(alpha),
                    );
                    ui.painter().galley(bounds.min, galley, color);
                }
                if let Some((label, started)) = &self.view.zoom_notice {
                    if started.elapsed() < Duration::from_secs(3) {
                        egui::Area::new(egui::Id::new("zoom_notice"))
                            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 70.0))
                            .interactable(false)
                            .order(egui::Order::Foreground)
                            .show(ctx, |ui| {
                                egui::Frame::NONE
                                    .fill(Color32::from_black_alpha(220))
                                    .corner_radius(6.0)
                                    .inner_margin(14.0)
                                    .show(ui, |ui| {
                                        let galley = ui.painter().layout_no_wrap(
                                            t(label),
                                            egui::FontId::proportional(24.0),
                                            Color32::WHITE,
                                        );
                                        let (_, bounds) = ui.allocate_space(galley.size());
                                        ui.painter().galley(bounds.min, galley.clone(), Color32::WHITE);
                                        ui.painter().galley(
                                            bounds.min + Vec2::new(0.5, 0.0),
                                            galley,
                                            Color32::WHITE,
                                        );
                                    });
                            });
                        ctx.request_repaint_after(
                            Duration::from_secs(3) - started.elapsed().min(Duration::from_secs(3)),
                        );
                    }
                }
                if self.background.busy
                    || self
                        .document
                        .loading
                        .as_ref()
                        .map(|(_, t)| t.elapsed() > Duration::from_millis(250))
                        .unwrap_or(false)
                {
                    let text = self
                        .background
                        .batch_progress
                        .map(|(n, t)| format!("Convertendo {n}/{t}"))
                        .unwrap_or_else(|| "Processando".into());
                    ui.painter().text(
                        rect.left_bottom() + Vec2::new(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        i18n::t(&text),
                        egui::FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                } else if let Some((s, t)) = &self.feedback.notice {
                    if t.elapsed() < Duration::from_secs(4) {
                        ui.painter().text(
                            rect.left_bottom() + Vec2::new(12.0, -12.0),
                            egui::Align2::LEFT_BOTTOM,
                            i18n::t(s),
                            egui::FontId::proportional(13.0),
                            Color32::LIGHT_GRAY,
                        );
                    }
                }
            });
    }
}
