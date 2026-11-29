//! Modal dialogs: the shared window frame and one module per dialog.

mod about;
mod confirmations;
mod dependencies;
mod effect;
mod go_to;
mod help;
mod information;
mod manual_ratio;
mod rename;
mod resize;
mod save_original;
mod search;

pub(crate) use confirmations::{Delete, Unsaved};
pub(crate) use go_to::GoTo;
pub(crate) use manual_ratio::ManualRatio;
pub(crate) use rename::Rename;
pub(crate) use resize::Resize;

use super::{
    messages::Message,
    settings::{SettingsPage, Theme},
    ui::widgets::dialog_header,
    App,
};
use crate::{
    backend::Format,
    batch, dialog_art, effects,
    i18n::{t, Language},
    icons, keymap, panorama, platform, preferences, save_dialog, FITS,
};
use eframe::egui::{self, Color32, Sense, Vec2};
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
}

/// The open modal dialog and its state.
pub(crate) enum Dialog {
    Saving {
        close_selected: bool,
    },
    Effect(effects::Adjustment),
    GoTo(GoTo),
    Panorama {
        files: Vec<panorama::Input>,
        vertical: bool,
        gap: String,
        color: [u8; 3],
    },
    ManualRatio(ManualRatio),
    Unsaved(Unsaved),
    FolderEnd {
        selected: usize,
    },
    Rename(Rename),
    Resize(Resize),
    Delete(Delete),
    Help,
    About,
    Information,
    SaveOriginal(PathBuf),
    SaveAs {
        format: Format,
        quality: u8,
        preserve_metadata: bool,
    },
    Dependencies,
    Settings,
    Search(String),
    Batch {
        files: Vec<PathBuf>,
        dest: PathBuf,
        format: Format,
        quality: u8,
        resize: bool,
        width: String,
        height: String,
        proportional: bool,
        percentage: bool,
        percent: String,
        rename: bool,
        name: String,
        digits: String,
        start: String,
        convert: bool,
        preserve_ai: bool,
    },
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
            Dialog::Saving { .. } => "Salvando imagem",
            Dialog::Effect(..) => "Efeitos",
            Dialog::GoTo(..) => "Ir para imagem",
            Dialog::Panorama { .. } => "Criar panorama",
            Dialog::Unsaved { .. } => "Alterações não salvas",
            Dialog::FolderEnd { .. } => "Fim da pasta",
            Dialog::Rename(..) => "Renomear arquivo",
            Dialog::ManualRatio { .. } => "Proporção manual",
            Dialog::Resize(..) => "Redimensionar",
            Dialog::Delete { .. } => "Excluir arquivo",
            Dialog::Help => "LumeView · Atalhos",
            Dialog::About => "Sobre o LumeView",
            Dialog::Information => "Informações da imagem",
            Dialog::SaveOriginal(_) => "Salvar no formato original",
            Dialog::SaveAs { .. } => "Salvar imagem",
            Dialog::Dependencies => "Dependências",
            Dialog::Settings => "Preferências",
            Dialog::Search(_) => "Procurar na pasta",
            Dialog::Batch { .. } => "Converter em lote",
        }
    }

    /// The artwork shown to the right of the content, with the content width.
    fn artwork(&self) -> Option<(dialog_art::Kind, f32)> {
        match self {
            Dialog::Delete { .. } => Some((dialog_art::Kind::Delete, 440.0)),
            Dialog::Rename(..) => Some((dialog_art::Kind::Rename, 400.0)),
            Dialog::Settings => Some((dialog_art::Kind::Preferences, 760.0)),
            Dialog::Batch { .. } => Some((dialog_art::Kind::Batch, 620.0)),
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
                        | Dialog::Delete { .. }
                        | Dialog::FolderEnd { .. }
                        | Dialog::Unsaved { .. }
                ) {
                    ui.add_space(4.0);
                    ui.separator();
                    let label = if matches!(
                        dialog,
                        Dialog::Effect(..)
                            | Dialog::Rename(..)
                            | Dialog::Resize(..)
                            | Dialog::ManualRatio { .. }
                            | Dialog::SaveOriginal(_)
                            | Dialog::SaveAs { .. }
                            | Dialog::Batch { .. }
                    ) {
                        "Cancelar"
                    } else {
                        "Fechar"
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
}

impl App {
    /// Shows the error message `e` in a modal that clears `feedback.error` when dismissed.
    fn show_error(&mut self, ctx: &egui::Context, e: &str) {
        egui::Modal::new(egui::Id::new("error-dialog"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(16.0).corner_radius(8))
            .show(ctx, |ui| {
                ui.set_width(480.0);
                if dialog_header(ui, "Aviso") {
                    self.feedback.error = None;
                }
                ui.label(t(e));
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
        Dialog::Delete(state) => confirmations::show_delete(app, ui, state),
        Dialog::Information => information::show(app, ui, information_width, information_height),
        Dialog::SaveAs { format, quality, preserve_metadata } => {
            let mut outcome = Outcome::Keep;
            ui.set_width(430.0);
            ui.label(t("Formato"));
            ui.horizontal(|ui| {
                ui.radio_value(format, Format::Jpeg, "JPG");
                ui.radio_value(format, Format::Png, "PNG");
                ui.radio_value(format, Format::Webp, "WebP");
                ui.radio_value(format, Format::Jxl, "JPEG XL");
            });
            if *format != Format::Png {
                egui::ComboBox::from_label(t("Qualidade"))
                    .selected_text(save_dialog::quality_label(*quality))
                    .show_ui(ui, |ui| {
                        for preset in save_dialog::QUALITY_PRESETS {
                            ui.selectable_value(quality, preset, save_dialog::quality_label(preset));
                        }
                    });
            }
            ui.separator();
            if app.document.path.is_some() || app.document.book.is_some() {
                ui.checkbox(preserve_metadata, t("Preservar metadados"));
            }
            if ui.button(t("Salvar")).clicked() {
                let quality = (*format != Format::Png).then_some(*quality);
                if app.export_dialog_with_metadata(*format, *preserve_metadata, quality) {
                    app.settings.remember_save(*format, quality);
                }
                outcome = Outcome::Close;
            }
            if let Some(path) = app.document.path.clone() {
                if ui.button(t("Salvar no formato original")).clicked() {
                    app.feedback.dialog = Some(Dialog::SaveOriginal(path));
                    outcome = Outcome::Close;
                }
            }
            outcome
        }
        Dialog::SaveOriginal(path) => save_original::show(app, ui, path),
        Dialog::Settings => {
            ui.set_min_width(760.0);
            ui.set_max_width(760.0);
            ui.horizontal_top(|ui| {
        ui.set_max_height(400.0);
        ui.allocate_ui_with_layout(Vec2::new(170.0,400.0),egui::Layout::top_down(egui::Align::Min),|ui|{
            for (page, label) in [
                (SettingsPage::Appearance, "Aparência"),
                (SettingsPage::Toolbar, "Barra de ferramentas"),
                (SettingsPage::Viewing, "Visualização"),
                (SettingsPage::Fullscreen, "Tela cheia / Apresentação"),
                (SettingsPage::Export, "Exportação"),
                (SettingsPage::Language, "Idioma"),
                (SettingsPage::Shortcuts, "Atalhos"),
            ] {
                ui.selectable_value(&mut app.feedback.settings_page, page, t(label));
            }
        });
        ui.add_sized([1.0,400.0],egui::Separator::default().vertical());
        ui.allocate_ui_with_layout(Vec2::new(560.0,400.0),egui::Layout::top_down(egui::Align::Min),|ui|{
            egui::ScrollArea::vertical().max_height(400.0).show(ui,|ui|{
                match app.feedback.settings_page {
                    SettingsPage::Appearance => {
                        ui.heading(t("Aparência"));ui.separator();
                        ui.checkbox(&mut app.settings.checkerboard,t("Fundo quadriculado para transparência"));
                        ui.label(t("Transparência dos menus"));
                        ui.add(egui::Slider::new(&mut app.settings.menu_transparency,0..=100).suffix("%"));
                        ui.label(t("Tema"));
                        for (theme,name) in [(Theme::Dark,"Escuro"),(Theme::Light,"Claro"),(Theme::Neon,"Neon + preto"),(Theme::System,"Sistema")]{if ui.radio_value(&mut app.settings.theme,theme,t(name)).clicked() && theme==Theme::Neon {app.settings.screen_color=[0,0,0];}}
                        if app.settings.theme==Theme::Neon {ui.horizontal(|ui| {ui.label(t("Cor neon"));preferences::color_button(ui,&t("Escolher"),&mut app.settings.neon_color);});}
                    }
                    SettingsPage::Toolbar => {
                        ui.heading(t("Barra de ferramentas"));
                        ui.separator();
                        let buttons = &mut app.settings.toolbar_buttons;
                        ui.checkbox(&mut buttons.open, t("Abrir"));
                        ui.checkbox(&mut buttons.save, t("Salvar"));
                        ui.checkbox(&mut buttons.previous, t("Anterior"));
                        ui.checkbox(&mut buttons.next, t("Próxima"));
                        ui.checkbox(&mut buttons.zoom_out, t("Reduzir"));
                        ui.checkbox(&mut buttons.zoom_in, t("Ampliar"));
                        ui.checkbox(&mut buttons.recycle, t("Enviar à lixeira"));
                        ui.checkbox(&mut buttons.information, t("Informações da imagem"));
                    }
                    SettingsPage::Viewing => {
                        ui.heading(t("Visualização"));ui.separator();
                        ui.checkbox(&mut app.settings.auto_restart,t("Reiniciar automaticamente ao chegar ao fim da pasta"));
                        let mut top_left=app.settings.zoom_top_left;
                        if ui.checkbox(&mut top_left,t("Iniciar zoom no canto superior esquerdo (C)")).changed() {app.toggle_zoom_alignment();}
                        ui.separator();ui.label(t("Modo inicial"));
                        for (label,fit) in FITS {ui.radio_value(&mut app.settings.fit,fit,t(label));}
                    }
                    SettingsPage::Fullscreen => {
                        ui.heading(t("Tela cheia / Apresentação"));ui.separator();ui.label(t("Modo de zoom (1–7)"));
                        for (label,fit) in FITS {if ui.radio(app.view.wheel_fit==fit,t(label)).clicked(){app.set_fit(fit);}}
                        ui.separator();
                        ui.horizontal(|ui|{ui.label(t("Cor da tela"));preferences::color_button(ui,&t("Escolher"),&mut app.settings.screen_color);});
                        ui.horizontal(|ui|{ui.label(t("Cor do título em tela cheia"));preferences::color_button(ui,&t("Escolher"),&mut app.settings.title_color);});
                        ui.horizontal(|ui|{ui.label(t("Transparência do fundo do texto"));ui.add(egui::DragValue::new(&mut app.settings.title_background_transparency).range(0..=100).suffix("%"));});
                        ui.horizontal(|ui|{ui.label(t("Tamanho do texto"));ui.add(egui::DragValue::new(&mut app.settings.title_size).range(10.0..=36.0).suffix(" px"));});
                        ui.horizontal(|ui|{ui.label(t("Posição do texto"));for (i,name) in ["Topo","Meio","Embaixo"].iter().enumerate(){ui.radio_value(&mut app.settings.title_position,i as u8,t(name));}});
                        ui.horizontal(|ui|{ui.label(t("Alinhamento do texto"));for (i,name) in ["Esquerda","Centro","Direita"].iter().enumerate(){ui.radio_value(&mut app.settings.title_alignment,i as u8,t(name));}});
                        ui.checkbox(&mut app.settings.show_art_title,t("Mostrar título da arte (T, somente em tela cheia)"));
                        ui.checkbox(&mut app.chrome.hide_cursor,t("Ocultar cursor em tela cheia (F11)"));
                        ui.horizontal(|ui|{ui.label(t("Intervalo da apresentação"));ui.add(egui::DragValue::new(&mut app.settings.slide_seconds).range(1.0..=30.0).speed(0.5));ui.label(t("segundos"));});
                    }
                    SettingsPage::Export => {
                        ui.heading(t("Qualidade de exportação"));ui.separator();
                        ui.label("JPEG");ui.add(egui::Slider::new(&mut app.settings.jpeg_quality,1..=100).suffix("%"));
                        ui.label("WebP");ui.add(egui::Slider::new(&mut app.settings.webp_quality,1..=100).suffix("%"));
                        ui.label("JPEG XL");ui.add(egui::Slider::new(&mut app.settings.jxl_quality,1..=100).suffix("%"));
                    }
                    SettingsPage::Shortcuts => {
                        ui.heading(t("Atalhos personalizáveis"));ui.separator();
                        ui.label(t("Digite a tecla ou combinação, por exemplo Alt+K ou Ctrl+Shift+R."));
                        ui.small(t("Navegação, área de transferência, Esc e Enter mantêm os atalhos padrão."));
                        for (action,default) in keymap::ACTIONS {
                            ui.horizontal(|ui| {
                                ui.add_sized([255.0,24.0],egui::Label::new(t(action)));
                                let value=app.settings.shortcuts.entry((*default).into()).or_insert_with(||(*default).into());
                                ui.add(egui::TextEdit::singleline(value).desired_width(150.0));
                            });
                        }
                        if !keymap::validation(&app.settings.shortcuts) {ui.colored_label(Color32::RED,t("Atalho inválido, reservado ou repetido. Os padrões serão usados até corrigir."));}
                        if ui.button(t("Restaurar atalhos padrão")).clicked() {app.settings.shortcuts.clear();}
                    }
                    SettingsPage::Language => {
                        ui.heading(t("Idioma"));ui.separator();
                        ui.radio_value(&mut app.settings.language,Language::English,"English");
                        ui.radio_value(&mut app.settings.language,Language::Spanish,"Español");
                        ui.radio_value(&mut app.settings.language,Language::French,"Français");
                        ui.radio_value(&mut app.settings.language,Language::Italian,"Italiano");
                        ui.radio_value(&mut app.settings.language,Language::Portuguese,"Português");
                    }
                }
            });
        });
    });
            ui.separator();
            ui.small(t("Preferências são salvas ao fechar o aplicativo."));
            Outcome::Keep
        }
        Dialog::Dependencies => dependencies::show(ui),
        Dialog::About => about::show(app, ui),
        Dialog::Help => help::show(ui, shortcuts_art),
        Dialog::Search(query) => search::show(app, ui, query),
        Dialog::Panorama { files, vertical, gap, color } => {
            let mut outcome = Outcome::Keep;
            ui.set_width(520.0);
            if ui.button(t("Adicionar imagens")).clicked() {
                if let Some(selected) = platform::file_dialog()
                    .add_filter(
                        t("Imagens"),
                        &[
                            "jpg", "jpeg", "png", "webp", "avif", "gif", "bmp", "tif", "tiff", "heic", "ico",
                            "svg", "svgz",
                        ],
                    )
                    .pick_files()
                {
                    files.extend(selected.into_iter().map(panorama::Input::File));
                }
            }
            if ui
                .add_enabled(app.document.image.is_some(), egui::Button::new(t("Adicionar imagem aberta")))
                .clicked()
            {
                if let Some(pixels) = &app.document.image {
                    files.push(panorama::Input::Opened {
                        pixels: pixels.clone(),
                        name: app
                            .document
                            .path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| t("Documento em memória")),
                    });
                }
            }
            ui.label(t("A ordem abaixo define a sequência das imagens."));
            let mut change = None;
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for (index, path) in files.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if icons::tool_button(ui, "Mover para cima", index > 0) {
                            change = Some((index, 0));
                        }
                        if icons::tool_button(ui, "Mover para baixo", index + 1 < files.len()) {
                            change = Some((index, 1));
                        }
                        if icons::tool_button(ui, "Remover da lista", true) {
                            change = Some((index, 2));
                        }
                        ui.label(path.name()).on_hover_text(path.description());
                    });
                }
            });
            if let Some((index, action)) = change {
                match action {
                    0 => files.swap(index, index - 1),
                    1 => files.swap(index, index + 1),
                    _ => {
                        files.remove(index);
                    }
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.radio_value(vertical, false, t("Horizontal"));
                ui.radio_value(vertical, true, t("Vertical"));
            });
            ui.horizontal(|ui| {
                ui.label(t("Espaçamento (px)"));
                ui.add(egui::TextEdit::singleline(gap).desired_width(90.0));
            });
            preferences::color_button(ui, &t("Cor do espaçamento e fundo"), color);
            ui.label(t("Mantém o tamanho original e centraliza imagens de tamanhos diferentes."));
            ui.label(t("O panorama abre como nova imagem. Use Salvar para gravar."));
            let parsed_gap = gap.trim().parse::<u32>().ok().filter(|n| *n <= 10000);
            if ui
                .add_enabled(files.len() >= 2 && parsed_gap.is_some(), egui::Button::new(t("Criar panorama")))
                .clicked()
            {
                let (files, vertical, gap, color) = (files.clone(), *vertical, parsed_gap.unwrap(), *color);
                app.background.busy = true;
                app.background
                    .jobs
                    .spawn(move || Message::Panorama(panorama::create(&files, vertical, gap, color)));
                outcome = Outcome::Close;
            }
            outcome
        }
        Dialog::Batch {
            files,
            dest,
            format,
            quality,
            resize,
            width,
            height,
            proportional,
            percentage,
            percent,
            rename,
            name,
            digits,
            start,
            convert,
            preserve_ai,
        } => {
            let mut outcome = Outcome::Keep;
            ui.set_width(620.0);
            egui::ScrollArea::vertical().max_height(500.0).show(ui, |ui| {
                ui.label(format!("{} {}", files.len(), t("imagens selecionadas")));
                if ui.button(t("Selecionar imagens")).clicked() {
                    if let Some(f) = platform::file_dialog().pick_files() {
                        *files = f;
                    }
                }
                if ui.button(t("Usar imagens da pasta atual")).clicked() {
                    *files = app.document.files.clone();
                }
                ui.label(format!("{}: {}", t("Destino"), dest.display()));
                if ui.button(t("Escolher pasta de saída")).clicked() {
                    if let Some(p) = platform::file_dialog().pick_folder() {
                        *dest = p;
                    }
                }
                ui.checkbox(convert, t("Converter imagens"));
                if *convert {
                    ui.horizontal(|ui| {
                        ui.radio_value(format, Format::Jpeg, "JPEG");
                        ui.radio_value(format, Format::Webp, "WebP");
                        ui.radio_value(format, Format::Png, "PNG");
                        ui.radio_value(format, Format::Jxl, "JPEG XL");
                    });
                }
                ui.add(egui::Slider::new(quality, 1..=100).text(t("Qualidade")));
                ui.add_enabled(
                    *convert && matches!(*format, Format::Webp | Format::Jxl),
                    egui::Checkbox::new(preserve_ai, t("Preservar parâmetros de IA (EXIF)")),
                );
                ui.checkbox(resize, t("Redimensionar em lote"));
                if *resize {
                    ui.horizontal(|ui| {
                        ui.radio_value(percentage, false, t("Pixels"));
                        ui.radio_value(percentage, true, t("Porcentagem"));
                    });
                    if *percentage {
                        ui.horizontal(|ui| {
                            ui.label("%");
                            ui.add(egui::TextEdit::singleline(percent).desired_width(80.0));
                        });
                        ui.small(t("50% reduz largura e altura pela metade."));
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(t("Largura"));
                            ui.add(egui::TextEdit::singleline(width).desired_width(80.0));
                            ui.label(t("Altura"));
                            ui.add(egui::TextEdit::singleline(height).desired_width(80.0));
                        });
                        ui.checkbox(proportional, t("Manter proporção"));
                        ui.small(t("Com proporção mantida, as dimensões são os limites da imagem final."));
                    }
                }
                if !*convert && *resize {
                    ui.small(t("Mantém o formato original e salva cópias na pasta de saída."));
                }
                ui.separator();
                ui.checkbox(rename, t("Renomear em lote"));
                if *rename {
                    ui.horizontal(|ui| {
                        ui.label(t("Nome base"));
                        ui.add(egui::TextEdit::singleline(name).desired_width(200.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(t("Número de dígitos"));
                        ui.add(egui::TextEdit::singleline(digits).desired_width(55.0));
                        ui.label(t("Número inicial"));
                        ui.add(egui::TextEdit::singleline(start).desired_width(100.0));
                    });
                    ui.small(t(if *convert || *resize {
                        "A numeração será aplicada aos arquivos exportados; originais preservados."
                    } else {
                        "Sem conversão, renomeia os arquivos originais na própria pasta e mantém a extensão."
                    }));
                }
                let dimensions =
                    width.trim().parse::<u32>().ok().zip(height.trim().parse::<u32>().ok()).filter(
                        |(w, h)| {
                            *w > 0
                                && *h > 0
                                && *w <= 30000
                                && *h <= 30000
                                && u64::from(*w) * u64::from(*h) <= 100_000_000
                        },
                    );
                let scale = percent
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|p| p.is_finite() && *p > 0.0 && *p <= 1000.0);
                let resize_option = if *percentage {
                    scale.map(batch::Resize::Percent)
                } else {
                    dimensions.map(|(w, h)| batch::Resize::Pixels(w, h, *proportional))
                };
                let naming = digits
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .zip(start.trim().parse::<u64>().ok())
                    .map(|(digits, start)| batch::Naming { base: name.clone(), digits, start })
                    .filter(|n| n.filename(files.len().saturating_sub(1), format.ext()).is_ok());
                if let Some(naming) = naming.as_ref().filter(|_| *rename) {
                    let extension = if *convert {
                        format.ext().to_owned()
                    } else {
                        files
                            .first()
                            .and_then(|p| p.extension())
                            .map(|e| e.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "jpg".into())
                    };
                    ui.label(naming.filename(0, &extension).unwrap_or_default());
                }
                let valid = !files.is_empty()
                    && (*convert || *resize || *rename)
                    && (!(*convert || *resize) || dest.is_dir())
                    && (!*rename || naming.is_some())
                    && (!*resize || resize_option.is_some());
                if ui.add_enabled(valid, egui::Button::new(t("Executar lote"))).clicked() {
                    app.start_batch(
                        files.clone(),
                        dest.clone(),
                        *format,
                        *quality,
                        if *resize { resize_option } else { None },
                        if *rename { naming } else { None },
                        *convert,
                        *preserve_ai,
                    );
                    outcome = Outcome::Close;
                }
            });

            outcome
        }
    }
}
