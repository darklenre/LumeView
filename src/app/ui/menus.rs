//! The menu bar and the submenus it shares with the canvas context menu.

use crate::app::actions::{FITS, RATIOS};
use crate::{
    app::{
        dialogs::{Batch, Dialog, ManualRatio, Rename, Resize},
        ui::widgets::item,
        App,
    },
    backend::Format,
    effects,
    i18n::t,
    keymap,
    model::Crop,
};
use eframe::egui::{self, Color32, Pos2};
use std::{path::Path, time::Instant};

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
                let menu_width = ["Arquivo", "Editar", "Imagem", "Exibir", "Ajuda"]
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
                            || matches!(self.feedback.dialog, Some(Dialog::Delete { .. }))
                        {
                            ui.disable();
                        }
                        egui::menu::bar(ui, |ui| {
                            ui.menu_button(t("Arquivo"), |ui| {
                                if item(ui, "Abrir", "Ctrl+O") {
                                    self.choose_open();
                                }
                                if item(ui, "Salvar imagem", "Ctrl+S") {
                                    self.save_original();
                                }
                                if ui
                                    .add_enabled(
                                        self.document.image.is_some(),
                                        egui::Button::new(t("Imprimir"))
                                            .shortcut_text(keymap::current_label("Ctrl+P")),
                                    )
                                    .clicked()
                                {
                                    ui.close_menu();
                                    self.print_image();
                                }
                                if item(ui, "Renomear", "F2") {
                                    if let Some(p) = &self.document.path {
                                        self.feedback.dialog = Some(Dialog::Rename(Rename {
                                            name: p.file_stem().unwrap_or_default().to_string_lossy().into(),
                                            extension: p
                                                .extension()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .into_owned(),
                                            focus: true,
                                        }));
                                    }
                                }
                                ui.separator();
                                ui.menu_button(t("Exportar"), |ui| {
                                    for (format, label, shortcut) in [
                                        (Format::Png, "Exportar PNG (sem perdas)".to_owned(), "Q"),
                                        (
                                            Format::Webp,
                                            format!("Exportar WebP (Qld {}%)", self.settings.webp_quality),
                                            "W",
                                        ),
                                        (
                                            Format::Jpeg,
                                            format!("Exportar JPEG (Qld {}%)", self.settings.jpeg_quality),
                                            "E",
                                        ),
                                        (
                                            Format::Jxl,
                                            format!("Exportar JPEG XL (Qld {}%)", self.settings.jxl_quality),
                                            "X",
                                        ),
                                    ] {
                                        if item(ui, &label, shortcut) {
                                            self.export_dialog(format);
                                        }
                                    }
                                });
                                if item(ui, "Converter em lote", "") {
                                    self.feedback.dialog = Some(Dialog::Batch(Batch {
                                        files: vec![],
                                        dest: self
                                            .document
                                            .path
                                            .as_ref()
                                            .and_then(|p| p.parent())
                                            .unwrap_or(Path::new("."))
                                            .into(),
                                        format: Format::Webp,
                                        quality: 80,
                                        resize: false,
                                        width: "1920".into(),
                                        height: "1080".into(),
                                        proportional: true,
                                        percentage: false,
                                        percent: "50".into(),
                                        rename: false,
                                        name: "image_".into(),
                                        digits: "3".into(),
                                        start: "1".into(),
                                        convert: true,
                                        preserve_ai: false,
                                    }));
                                }
                                ui.separator();
                                if item(ui, "Mover arquivo", "F7") {
                                    self.move_file(false);
                                }
                                if item(ui, "Copiar arquivo", "F8") {
                                    self.move_file(true);
                                }
                                if item(ui, "Enviar à lixeira", "Del") {
                                    self.confirm_delete(false);
                                }
                                if item(ui, "Excluir permanentemente", "Shift+Del") {
                                    self.confirm_delete(true);
                                }
                                ui.separator();
                                if item(ui, "Sair", "Esc") {
                                    self.close_program(ctx);
                                }
                            });
                            ui.menu_button(t("Editar"), |ui| {
                                if item(ui, "Desfazer", "Ctrl+Z") {
                                    self.undo(ctx);
                                }
                                if item(ui, "Refazer", "Ctrl+J") {
                                    self.redo(ctx);
                                }
                                ui.separator();
                                if item(ui, "Copiar imagem / seleção", "Ctrl+C") {
                                    self.clipboard_copy();
                                }
                                if item(ui, "Colar como nova imagem", "Ctrl+V") {
                                    self.clipboard_paste(ctx);
                                }
                                if item(ui, "Selecionar imagem inteira", "Ctrl+A") {
                                    let (w, h) = self.dimensions();
                                    self.edits.selection = Some(Crop { x: 0, y: 0, w, h });
                                }
                                if item(ui, "Cancelar seleção", "Esc") {
                                    self.edits.selection = None;
                                    self.edits.lossless = false;
                                }
                                ui.separator();
                                if item(ui, "Procurar na pasta", "Ctrl+F") {
                                    self.feedback.dialog = Some(Dialog::Search(String::new()));
                                }
                                if item(ui, "Preferências", "P") {
                                    self.feedback.dialog = Some(Dialog::Settings);
                                }
                            });
                            ui.menu_button(t("Imagem"), |ui| {
                                if item(ui, "Criar panorama", "") {
                                    self.panorama_dialog();
                                }
                                ui.separator();
                                if item(ui, "Informações da imagem", "I") {
                                    self.show_information();
                                }
                                ui.separator();
                                ui.menu_button(t("Recortar"), |ui| {
                                    self.crop_choices(ui, false);
                                });
                                let jpeg_crop = self.document.jpeg.is_some() && !self.edits.dirty;
                                ui.add_enabled_ui(jpeg_crop, |ui| {
                                    ui.menu_button(t("Recorte JPEG sem perdas"), |ui| {
                                        self.crop_choices(ui, true);
                                    });
                                });
                                if item(ui, "Aplicar recorte", "Enter / Ctrl+Y") {
                                    self.apply_crop(ctx);
                                }
                                ui.add_enabled_ui(self.edits.selection.is_some(), |ui| {
                                    if item(ui, "Inverter proporção", "") {
                                        self.invert_crop_ratio();
                                    }
                                });
                                ui.separator();
                                ui.menu_button(t("Transformar"), |ui| {
                                    ui.add_enabled_ui(
                                        self.document.jpeg.is_some() && !self.edits.dirty,
                                        |ui| {
                                            ui.menu_button(t("Rotação JPEG sem perdas"), |ui| {
                                                for (label, degrees) in [
                                                    ("Girar 90° à direita", 90),
                                                    ("Girar 90° à esquerda", 270),
                                                    ("Girar 180°", 180),
                                                ] {
                                                    if item(ui, label, "") {
                                                        self.rotate_lossless(degrees);
                                                    }
                                                }
                                            });
                                        },
                                    );
                                    if item(ui, "Girar 90° à direita", "") {
                                        self.edit(ctx, image::imageops::rotate90);
                                    }
                                    if item(ui, "Girar 180°", "") {
                                        self.edit(ctx, image::imageops::rotate180);
                                    }
                                    if item(ui, "Girar 90° à esquerda", "") {
                                        self.edit(ctx, image::imageops::rotate270);
                                    }
                                    if item(ui, "Espelhar horizontalmente", "") {
                                        self.edit(ctx, image::imageops::flip_horizontal);
                                    }
                                    if item(ui, "Espelhar verticalmente", "") {
                                        self.edit(ctx, image::imageops::flip_vertical);
                                    }
                                });
                                ui.menu_button(t("Efeitos"), |ui| {
                                    if item(ui, "Preto e branco", "Ctrl+G") {
                                        self.apply_effect(effects::Effect::Grayscale);
                                    }
                                    if item(ui, "Sépia", "") {
                                        self.apply_effect(effects::Effect::Sepia);
                                    }
                                    if item(ui, "Negativo", "") {
                                        self.apply_effect(effects::Effect::Negative);
                                    }
                                    for (label, effect) in [
                                        (
                                            "Brilho e contraste",
                                            effects::Effect::BrightnessContrast {
                                                brightness: 0.0,
                                                contrast: 0.0,
                                            },
                                        ),
                                        ("Saturação", effects::Effect::Saturation(100.0)),
                                        ("Tons quentes ou frios", effects::Effect::Temperature(0.0)),
                                        ("Posterizar", effects::Effect::Posterize(4)),
                                    ] {
                                        if item(ui, label, "") {
                                            if let Some(image) = &self.document.image {
                                                self.feedback.dialog = Some(Dialog::Effect(
                                                    effects::Adjustment::new(image, effect),
                                                ));
                                            }
                                        }
                                    }
                                });
                                if item(ui, "Redimensionar", "Ctrl+R") {
                                    let (w, h) = self.dimensions();
                                    self.feedback.dialog = Some(Dialog::Resize(Resize {
                                        width: w.to_string(),
                                        height: h.to_string(),
                                        locked: true,
                                    }));
                                }
                            });
                            ui.menu_button(t("Exibir"), |ui| {
                                if self.animation.current.is_some()
                                    && ui
                                        .checkbox(&mut self.animation.paused, t("Pausar animação GIF"))
                                        .changed()
                                {
                                    self.animation.loops = 0;
                                }
                                ui.checkbox(&mut self.settings.show_toolbar, t("Barra de ferramentas"));
                                ui.checkbox(
                                    &mut self.edits.editor.enabled,
                                    format!("{} (F12)", t("Painel de pintura")),
                                );
                                ui.checkbox(&mut self.settings.show_status_bar, t("Barra de status"));
                                if ui
                                    .checkbox(&mut self.settings.show_title_bar, t("Barra de título"))
                                    .changed()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                                        self.settings.show_title_bar,
                                    ));
                                }
                                ui.separator();
                                self.view_rotation_menu(ui);
                                if item(ui, "Recarregar imagem e pasta", "F5") {
                                    if let Some(p) = self.source_path() {
                                        self.open(p);
                                    }
                                }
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
                                if self.slideshow.active
                                    && item(
                                        ui,
                                        if self.slideshow.paused { "Continuar" } else { "Pausar" },
                                        "F9",
                                    )
                                {
                                    self.slideshow.paused = !self.slideshow.paused;
                                }

                                ui.separator();

                                if item(ui, "Tela cheia / janela", "Enter / F") {
                                    self.toggle_fullscreen(ctx);
                                }
                                ui.menu_button(t("Zoom"), |ui| {
                                    if item(ui, "Ampliar", "+ / =") {
                                        self.zoom_by(1.25);
                                    }
                                    if item(ui, "Reduzir", "−") {
                                        self.zoom_by(0.8);
                                    }
                                    ui.separator();
                                    for (label, fit) in FITS {
                                        if item(ui, label, "") {
                                            self.set_fit(fit);
                                        }
                                    }
                                });
                            });
                            ui.menu_button(t("Ajuda"), |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                let font = egui::TextStyle::Button.resolve(ui.style());
                                let measure = |text: String| {
                                    ui.painter()
                                        .layout_no_wrap(text, font.clone(), ui.visuals().text_color())
                                        .size()
                                        .x
                                };
                                let width = (measure(t("Atalhos"))
                                    + measure(keymap::current_label("F1"))
                                    + ui.spacing().item_spacing.x)
                                    .max(measure(t("Sobre")))
                                    + 2.0 * ui.spacing().button_padding.x
                                    + 4.0;
                                ui.set_width(width);
                                if item(ui, "Atalhos", "F1") {
                                    self.feedback.dialog = Some(Dialog::Help);
                                }
                                if item(ui, "Sobre", "") {
                                    self.feedback.dialog = Some(Dialog::About);
                                }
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
        ui.menu_button(t("Girar exibição"), |ui| {
            if item(ui, "Girar exibição 90° à direita", "R") {
                self.rotate_view(Some(true));
            }
            if item(ui, "Girar exibição 90° à esquerda", "L") {
                self.rotate_view(Some(false));
            }
            ui.add_enabled_ui(!self.view.rotation.is_default(), |ui| {
                if item(ui, "Restaurar orientação da exibição", "") {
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
        if item(ui, "Proporção manual", "") {
            self.feedback.dialog = Some(Dialog::ManualRatio(ManualRatio {
                width: self.settings.manual_ratio[0].to_string(),
                height: self.settings.manual_ratio[1].to_string(),
                lossless,
            }));
        }
    }
}
