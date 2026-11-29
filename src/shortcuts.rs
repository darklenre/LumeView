//! The keyboard shortcut registry: every keyboard action with its default key, the keys users
//! may remap, the labels shown in menus, the F1 list, and the conversion of a key press into an
//! action. The paint tool keys belong to the editor and appear here only as F1 rows.

use eframe::egui::{Key, Modifiers};
use std::collections::BTreeMap;

/// A keyboard action of the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    RotateViewRight,
    RotateViewLeft,
    Open,
    Save,
    ExportJpeg,
    ExportWebp,
    ExportPng,
    ExportJxl,
    Print,
    Information,
    Preferences,
    Rename,
    Reload,
    MoveFile,
    CopyFile,
    ToggleFullscreen,
    Undo,
    Redo,
    ApplyCrop,
    Resize,
    Grayscale,
    Search,
    RandomImage,
    Slideshow,
    PauseSlideshow,
    Help,
    ToggleZoomAlignment,
    /// Esc: stops a batch, cancels the selection, leaves fullscreen or closes the program.
    Cancel,
    /// Enter: applies the selected crop, or toggles fullscreen without a selection.
    Confirm,
    /// T: shows or hides the artwork title in fullscreen.
    ToggleArtTitle,
    /// F12: shows or hides the paint panel.
    PaintPanel,
    /// F11: hides or shows the mouse cursor.
    ToggleCursor,
    /// Del: moves the file to the recycle bin after confirmation.
    Trash,
    /// Shift+Del: deletes the file permanently after confirmation.
    DeletePermanently,
    ZoomIn,
    ZoomOut,
    SelectAll,
    Copy,
    Paste,
    OriginalSize,
    /// Ctrl+Shift+L: starts a lossless JPEG crop with the last ratio.
    LosslessCrop,
    /// Ctrl+N: opens the current file in another window.
    NewWindow,
    FirstImage,
    LastImage,
    PreviousImage,
    NextImage,
    /// Ctrl+Space: five images forward, unless a selection exists.
    SkipForward,
    /// Ctrl+Backspace: five images back, unless a selection exists.
    SkipBack,
    /// Ctrl+0–9: moves by this many images (0 = 10; Shift goes back).
    Jump(isize),
    /// An arrow key with its modifiers: moves or resizes the selection, navigates or pans.
    Arrow(Key, Modifiers),
    /// Page Down (1) or Page Up (-1) with its modifiers: scrolls the image or moves the selection.
    ScrollPage(i32, Modifiers),
    /// Home: scrolls to the left edge of a zoomed image, otherwise shows the first image.
    Home,
    /// 1–7: the zoom mode with this number, as listed in the View menu.
    Fit(usize),
}

/// A key of the registry.
pub struct Shortcut {
    pub action: Action,
    /// The Portuguese name of the action shown in the settings dialog. Only remappable keys have
    /// one; the F1 list describes keys with its own rows.
    pub label: Option<&'static str>,
    /// The default key. For remappable keys it is also the key of the remap in
    /// `Settings.shortcuts`, so it must never change.
    pub default: &'static str,
}

impl Shortcut {
    /// Whether users may assign another key to this entry in the settings dialog.
    pub fn remappable(&self) -> bool {
        self.label.is_some()
    }
}

const fn remappable(action: Action, label: &'static str, default: &'static str) -> Shortcut {
    Shortcut { action, label: Some(label), default }
}

const fn fixed(action: Action, default: &'static str) -> Shortcut {
    Shortcut { action, label: None, default }
}

/// Every key: the remappable keys in the order of the settings dialog, then the fixed keys.
/// An action may have several entries; the first one gives its menu label.
/// Navigation, text clipboard, Escape and Enter remain standard system keys.
pub const SHORTCUTS: &[Shortcut] = &[
    remappable(Action::RotateViewRight, "Girar exibição 90° à direita", "R"),
    remappable(Action::RotateViewLeft, "Girar exibição 90° à esquerda", "L"),
    remappable(Action::Open, "Abrir", "Ctrl+O"),
    remappable(Action::Save, "Salvar imagem", "Ctrl+S"),
    remappable(Action::ExportJpeg, "Exportar JPEG", "E"),
    remappable(Action::ExportWebp, "Exportar WebP", "W"),
    remappable(Action::ExportPng, "Exportar PNG", "Q"),
    remappable(Action::ExportJxl, "Exportar JPEG XL", "X"),
    remappable(Action::Print, "Imprimir", "Ctrl+P"),
    remappable(Action::Information, "Informações da imagem", "I"),
    remappable(Action::Preferences, "Preferências", "P"),
    remappable(Action::Rename, "Renomear", "F2"),
    remappable(Action::Reload, "Recarregar imagem e pasta", "F5"),
    remappable(Action::MoveFile, "Mover arquivo", "F7"),
    remappable(Action::CopyFile, "Copiar arquivo", "F8"),
    remappable(Action::ToggleFullscreen, "Tela cheia / janela", "F"),
    remappable(Action::Undo, "Desfazer", "Ctrl+Z"),
    remappable(Action::Redo, "Refazer", "Ctrl+J"),
    remappable(Action::ApplyCrop, "Aplicar recorte", "Ctrl+Y"),
    remappable(Action::Resize, "Redimensionar", "Ctrl+R"),
    remappable(Action::Grayscale, "Escala de cinza", "Ctrl+G"),
    remappable(Action::Search, "Procurar na pasta", "Ctrl+F"),
    remappable(Action::RandomImage, "Imagem aleatória", "Ctrl+M"),
    remappable(Action::Slideshow, "Apresentação", "Ctrl+W"),
    remappable(Action::PauseSlideshow, "Pausar / continuar apresentação", "F9"),
    remappable(Action::Help, "Atalhos", "F1"),
    remappable(Action::ToggleZoomAlignment, "Alternar zoom entre centro e canto superior esquerdo", "C"),
    fixed(Action::Cancel, "Esc"),
    fixed(Action::Confirm, "Enter"),
    fixed(Action::ToggleArtTitle, "T"),
    fixed(Action::Rename, "F6"),
    fixed(Action::ToggleCursor, "F11"),
    fixed(Action::PaintPanel, "F12"),
    fixed(Action::Trash, "Del"),
    fixed(Action::DeletePermanently, "Shift+Del"),
    fixed(Action::ZoomIn, "+ / ="),
    fixed(Action::ZoomOut, "−"),
    fixed(Action::SelectAll, "Ctrl+A"),
    fixed(Action::Copy, "Ctrl+C"),
    fixed(Action::Copy, "Ctrl+Insert"),
    fixed(Action::Paste, "Ctrl+V"),
    fixed(Action::OriginalSize, "Ctrl+H"),
    fixed(Action::LosslessCrop, "Ctrl+Shift+L"),
    fixed(Action::NewWindow, "Ctrl+N"),
    fixed(Action::FirstImage, "Ctrl+Home"),
    fixed(Action::LastImage, "Ctrl+End"),
];

/// A row of the F1 list.
pub enum HelpRow {
    /// The defaults of these actions' keys, joined with " / ", and a description.
    Keys(&'static [Action], &'static str),
    /// The row of [`HELP_ONLY`] with this key text.
    Only(&'static str),
}

/// F1 rows that describe no single registry key: mouse gestures, modifier combinations, key
/// groups and the paint tool keys.
pub const HELP_ONLY: &[(&str, &str)] = &[
    ("← / →", "Imagem anterior / próxima; com seleção, mover recorte"),
    ("↑ / ↓", "Mover imagem verticalmente; com seleção, mover recorte"),
    ("Espaço / Backspace", "Próxima / anterior"),
    ("Page Down / Page Up", "Rolar para baixo / cima; novo pressionamento no limite muda a imagem"),
    ("Ctrl + navegação", "Pular 5 imagens"),
    ("Ctrl + 0–9", "Avançar N (0 = 10); Shift inverte"),
    ("+ ou = / −", "Ampliar / reduzir"),
    ("1–7", "Modos de ajuste, conforme menu Exibir"),
    ("Duplo clique esquerdo", "Tela cheia / janela"),
    ("B / H / J / S / I", "Pintura: pincel / mão / correção localizada / carimbo / conta-gotas"),
    ("M ou V / C / G / T", "Pintura: selecionar e mover / recortar / balde de tinta / texto"),
    ("U / Shift+U", "Pintura: última forma / alternar entre formas"),
    ("Shift+J", "Pintura: alternar correção localizada / remover"),
    ("Ctrl + setas", "Redimensionar seleção proporcionalmente"),
    ("Shift + setas", "Mover seleção em passos maiores"),
    ("Alt + setas", "Alterar largura / altura da seleção"),
    (
        "Alt + arrastar botão direito",
        "Ajustar tamanho: pincel, carimbo e correção localizada; dureza: somente pincel",
    ),
    ("Pause (Windows)", "Pausar apresentação; outra tecla continua"),
];

/// The F1 list in display order.
pub const HELP: &[HelpRow] = &[
    HelpRow::Only("← / →"),
    HelpRow::Only("↑ / ↓"),
    HelpRow::Only("Espaço / Backspace"),
    HelpRow::Only("Page Down / Page Up"),
    HelpRow::Only("Ctrl + navegação"),
    HelpRow::Only("Ctrl + 0–9"),
    HelpRow::Keys(&[Action::FirstImage, Action::LastImage], "Primeira / última imagem"),
    HelpRow::Only("+ ou = / −"),
    HelpRow::Only("1–7"),
    HelpRow::Keys(&[Action::Confirm, Action::ToggleFullscreen], "Tela cheia / janela"),
    HelpRow::Only("Duplo clique esquerdo"),
    HelpRow::Keys(&[Action::ToggleArtTitle], "Mostrar / ocultar título da arte (tela cheia)"),
    HelpRow::Keys(&[Action::Cancel], "Cancelar seleção, sair da tela cheia ou fechar"),
    HelpRow::Keys(&[Action::Rename], "Renomear, incluindo extensão"),
    HelpRow::Keys(&[Action::Reload], "Recarregar imagem e pasta"),
    HelpRow::Keys(&[Action::MoveFile, Action::CopyFile], "Mover / copiar arquivo"),
    HelpRow::Keys(
        &[Action::Trash, Action::DeletePermanently],
        "Lixeira / exclusão permanente, com confirmação",
    ),
    HelpRow::Keys(&[Action::ToggleCursor], "Ocultar / mostrar cursor em tela cheia"),
    HelpRow::Only("B / H / J / S / I"),
    HelpRow::Only("M ou V / C / G / T"),
    HelpRow::Only("U / Shift+U"),
    HelpRow::Only("Shift+J"),
    HelpRow::Keys(&[Action::RotateViewRight], "Girar exibição 90° à direita"),
    HelpRow::Keys(&[Action::RotateViewLeft], "Girar exibição 90° à esquerda"),
    HelpRow::Keys(&[Action::PaintPanel], "Painel de pintura"),
    HelpRow::Keys(&[Action::Information], "Informações da imagem"),
    HelpRow::Keys(&[Action::Preferences], "Preferências"),
    HelpRow::Keys(&[Action::ToggleZoomAlignment], "Alternar zoom entre centro e canto superior esquerdo"),
    HelpRow::Keys(&[Action::ExportJpeg], "Exportar JPEG"),
    HelpRow::Keys(&[Action::ExportWebp], "Exportar WebP"),
    HelpRow::Keys(&[Action::ExportPng], "Exportar PNG"),
    HelpRow::Keys(&[Action::ExportJxl], "Exportar JPEG XL"),
    HelpRow::Keys(&[Action::Print], "Imprimir"),
    HelpRow::Keys(&[Action::Open], "Abrir imagem"),
    HelpRow::Keys(&[Action::Save], "Salvar imagem"),
    HelpRow::Keys(&[Action::SelectAll], "Selecionar / desselecionar tudo"),
    HelpRow::Keys(&[Action::Confirm, Action::ApplyCrop], "Aplicar recorte selecionado"),
    HelpRow::Keys(&[Action::LosslessCrop], "Iniciar recorte JPEG sem perdas"),
    HelpRow::Only("Ctrl + setas"),
    HelpRow::Only("Shift + setas"),
    HelpRow::Only("Alt + setas"),
    HelpRow::Keys(&[Action::Undo, Action::Redo], "Desfazer / refazer edições"),
    HelpRow::Keys(&[Action::Copy], "Copiar imagem ou seleção"),
    HelpRow::Keys(&[Action::Paste], "Colar como nova imagem"),
    HelpRow::Only("Alt + arrastar botão direito"),
    HelpRow::Keys(&[Action::OriginalSize], "Tamanho original"),
    HelpRow::Keys(&[Action::Grayscale], "Escala de cinza"),
    HelpRow::Keys(&[Action::Resize], "Redimensionar"),
    HelpRow::Keys(&[Action::Search], "Procurar na pasta"),
    HelpRow::Keys(&[Action::RandomImage], "Imagem aleatória"),
    HelpRow::Keys(&[Action::NewWindow], "Abrir em outra janela"),
    HelpRow::Keys(&[Action::Slideshow], "Iniciar / parar apresentação"),
    HelpRow::Keys(&[Action::PauseSlideshow], "Pausar / continuar apresentação"),
    HelpRow::Only("Pause (Windows)"),
];

/// The Portuguese key text and description of every F1 row, in display order. Key texts are
/// default keys; [`current_label`] shows them with the current remaps.
pub fn help_rows() -> Vec<(String, &'static str)> {
    HELP.iter()
        .filter_map(|row| match *row {
            HelpRow::Keys(actions, text) => {
                let keys: Vec<_> = actions
                    .iter()
                    .flat_map(|action| SHORTCUTS.iter().filter(move |shortcut| shortcut.action == *action))
                    .map(|shortcut| shortcut.default)
                    .collect();
                Some((keys.join(" / "), text))
            }
            HelpRow::Only(keys) => {
                HELP_ONLY.iter().find(|(k, _)| *k == keys).map(|(k, text)| (k.to_string(), *text))
            }
        })
        .collect()
}

fn remappable_defaults() -> impl Iterator<Item = &'static str> {
    SHORTCUTS.iter().filter(|shortcut| shortcut.remappable()).map(|shortcut| shortcut.default)
}

pub fn parse(value: &str) -> Option<(Key, Modifiers)> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in value.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => {
                m.ctrl = true;
                m.command = true;
            }
            "alt" => m.alt = true,
            "shift" => m.shift = true,
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(Key::from_name(part).or_else(|| Key::from_name(&part.to_ascii_uppercase()))?);
            }
        }
    }
    Some((key?, m))
}
pub fn migrate_jpeg_shortcut(map: &mut BTreeMap<String, String>) {
    if let Some(binding) = map.remove("S") {
        if binding != "S" {
            map.entry("E".into()).or_insert(binding);
        }
    }
}
// A new default must not invalidate an existing set of custom shortcuts.
pub fn preserve_existing_x_shortcut(map: &mut BTreeMap<String, String>) {
    if map.contains_key("X")
        || !remappable_defaults().any(|default| {
            default != "X"
                && map
                    .get(default)
                    .and_then(|value| parse(value))
                    .is_some_and(|binding| same(binding, (Key::X, Modifiers::NONE)))
        })
    {
        return;
    }
    for candidate in ["D", "K", "Y", "Alt+X", "Ctrl+Alt+X"] {
        map.insert("X".into(), candidate.into());
        if validate(map) {
            return;
        }
    }
    map.remove("X");
}
fn same(a: (Key, Modifiers), b: (Key, Modifiers)) -> bool {
    a.0 == b.0 && a.1.ctrl == b.1.ctrl && a.1.alt == b.1.alt && a.1.shift == b.1.shift
}
/// Whether `map` is a usable set of remaps: every remappable action gets a parseable, unique key
/// that is not reserved for navigation, the clipboard, the paint tools or other fixed keys.
pub fn validate(map: &BTreeMap<String, String>) -> bool {
    let mut assigned = Vec::new();
    for default in remappable_defaults() {
        let Some(binding) = parse(map.get(default).map(String::as_str).unwrap_or(default)) else {
            return false;
        };
        if assigned.iter().any(|previous| same(*previous, binding)) {
            return false;
        }
        let key = binding.0;
        if matches!(
            key,
            Key::Escape
                | Key::Enter
                | Key::Tab
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::Space
                | Key::Backspace
                | Key::Delete
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
                | Key::Num0
                | Key::Num1
                | Key::Num2
                | Key::Num3
                | Key::Num4
                | Key::Num5
                | Key::Num6
                | Key::Num7
                | Key::Num8
                | Key::Num9
                | Key::Plus
                | Key::Minus
                | Key::Equals
                | Key::F6
                | Key::F11
                | Key::F12
        ) || same(binding, parse("Ctrl+C").unwrap())
            || same(binding, parse("Ctrl+V").unwrap())
            || same(binding, parse("Ctrl+X").unwrap())
            || matches!(key, Key::Copy | Key::Cut | Key::Paste | Key::Insert)
            || ["Ctrl+A", "Ctrl+H", "Ctrl+N", "Ctrl+Shift+L", "T", "U"]
                .iter()
                .any(|s| same(binding, parse(s).unwrap()))
        {
            return false;
        }
        assigned.push(binding);
    }
    true
}
/// Translates a press into the default key of the action that `map` assigns to it. Returns
/// `None` for the default key of an action that was remapped to another key, and the press
/// unchanged for keys without a remappable action. An invalid `map` leaves every press unchanged.
pub fn remap(key: Key, m: Modifiers, map: &BTreeMap<String, String>) -> Option<(Key, Modifiers)> {
    if !validate(map) {
        return Some((key, m));
    }
    for default in remappable_defaults() {
        let assigned = parse(map.get(default).map(String::as_str).unwrap_or(default)).unwrap();
        if same((key, m), assigned) {
            return parse(default);
        }
    }
    if remappable_defaults().any(|default| same((key, m), parse(default).unwrap())) {
        None
    } else {
        Some((key, m))
    }
}
/// The action that a press triggers under the remaps in `map`.
pub fn action_for(key: Key, modifiers: Modifiers, remaps: &BTreeMap<String, String>) -> Option<Action> {
    let (key, modifiers) = remap(key, modifiers, remaps)?;
    action(key, modifiers)
}
/// The action of a press of default keys. Esc and Enter take any modifiers; F and T any but
/// Ctrl and Alt; the other keys are split into Ctrl (or Command) combinations and the rest.
fn action(key: Key, m: Modifiers) -> Option<Action> {
    match key {
        Key::Escape => Some(Action::Cancel),
        Key::Enter => Some(Action::Confirm),
        Key::F if !m.ctrl && !m.alt && !m.command => Some(Action::ToggleFullscreen),
        Key::T if !m.ctrl && !m.alt && !m.command => Some(Action::ToggleArtTitle),
        _ if m.ctrl || m.command => command_action(key, m),
        _ => plain_action(key, m),
    }
}
/// Actions of keys pressed with Ctrl (or Command).
fn command_action(key: Key, m: Modifiers) -> Option<Action> {
    if let Some(n) = digit(key) {
        let amount = if n == 0 { 10 } else { n as isize };
        return Some(Action::Jump(if m.shift { -amount } else { amount }));
    }
    Some(match key {
        Key::O => Action::Open,
        Key::P => Action::Print,
        Key::A => Action::SelectAll,
        Key::C | Key::Insert => Action::Copy,
        Key::V => Action::Paste,
        Key::Y => Action::ApplyCrop,
        Key::Z => Action::Undo,
        Key::J => Action::Redo,
        Key::H => Action::OriginalSize,
        Key::G => Action::Grayscale,
        Key::R => Action::Resize,
        Key::S if m.shift => Action::ExportWebp,
        Key::S => Action::Save,
        Key::L if m.shift => Action::LosslessCrop,
        Key::N => Action::NewWindow,
        Key::M => Action::RandomImage,
        Key::F => Action::Search,
        Key::W => Action::Slideshow,
        Key::Home => Action::FirstImage,
        Key::End => Action::LastImage,
        Key::PageUp => Action::PreviousImage,
        Key::PageDown => Action::NextImage,
        Key::Space => Action::SkipForward,
        Key::Backspace => Action::SkipBack,
        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => Action::Arrow(key, m),
        _ => return None,
    })
}
/// Actions of keys pressed without Ctrl (or Command).
fn plain_action(key: Key, m: Modifiers) -> Option<Action> {
    let unmodified = !m.alt && !m.shift;
    Some(match key {
        Key::F1 => Action::Help,
        Key::F2 | Key::F6 => Action::Rename,
        Key::F5 => Action::Reload,
        Key::F7 => Action::MoveFile,
        Key::F8 => Action::CopyFile,
        Key::F11 => Action::ToggleCursor,
        Key::F9 => Action::PauseSlideshow,
        Key::P => Action::Preferences,
        Key::C if unmodified => Action::ToggleZoomAlignment,
        Key::R if unmodified => Action::RotateViewRight,
        Key::L if unmodified => Action::RotateViewLeft,
        Key::I => Action::Information,
        Key::E => Action::ExportJpeg,
        Key::W => Action::ExportWebp,
        Key::Q => Action::ExportPng,
        Key::X if unmodified => Action::ExportJxl,
        Key::Delete if m.shift => Action::DeletePermanently,
        Key::Delete => Action::Trash,
        Key::Plus | Key::Equals => Action::ZoomIn,
        Key::Minus => Action::ZoomOut,
        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => Action::Arrow(key, m),
        Key::Space => Action::NextImage,
        Key::Backspace => Action::PreviousImage,
        Key::PageDown => Action::ScrollPage(1, m),
        Key::PageUp => Action::ScrollPage(-1, m),
        Key::Home => Action::Home,
        Key::End => Action::LastImage,
        _ => match digit(key) {
            Some(n @ 1..=7) => Action::Fit(n),
            _ => return None,
        },
    })
}
fn digit(key: Key) -> Option<usize> {
    match key {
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
fn map_label(default: &str, map: &BTreeMap<String, String>) -> String {
    map.get(default).cloned().unwrap_or_else(|| default.to_owned())
}
thread_local! {static CURRENT: std::cell::RefCell<BTreeMap<String,String>> = const {std::cell::RefCell::new(BTreeMap::new())};}
/// Sets the remaps that labels show; an invalid map shows the defaults.
pub fn set_current(map: &BTreeMap<String, String>) {
    CURRENT.with(|current| *current.borrow_mut() = if validate(map) { map.clone() } else { BTreeMap::new() });
}
/// `default` with the current remaps; each part of a " / " list is remapped on its own.
pub fn current_label(default: &str) -> String {
    CURRENT.with(|map| {
        let map = map.borrow();
        if let Some(value) = map.get(default) {
            return value.clone();
        }
        if default.contains(" / ") {
            return default.split(" / ").map(|part| map_label(part, &map)).collect::<Vec<_>>().join(" / ");
        }
        default.to_owned()
    })
}
/// The key of `action` as menus show it, with the current remaps; empty for an action without
/// a registry entry.
pub fn label(action: Action) -> String {
    SHORTCUTS
        .iter()
        .find(|shortcut| shortcut.action == action)
        .map_or_else(String::new, |shortcut| current_label(shortcut.default))
}
/// The keys of `actions` as menus show them, joined with " / ".
pub fn labels(actions: &[Action]) -> String {
    actions.iter().map(|action| label(*action)).collect::<Vec<_>>().join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The remappable actions with the labels and default keys of the settings dialog, in its order.
    const REMAPPABLE: &[(&str, &str)] = &[
        ("Girar exibição 90° à direita", "R"),
        ("Girar exibição 90° à esquerda", "L"),
        ("Abrir", "Ctrl+O"),
        ("Salvar imagem", "Ctrl+S"),
        ("Exportar JPEG", "E"),
        ("Exportar WebP", "W"),
        ("Exportar PNG", "Q"),
        ("Exportar JPEG XL", "X"),
        ("Imprimir", "Ctrl+P"),
        ("Informações da imagem", "I"),
        ("Preferências", "P"),
        ("Renomear", "F2"),
        ("Recarregar imagem e pasta", "F5"),
        ("Mover arquivo", "F7"),
        ("Copiar arquivo", "F8"),
        ("Tela cheia / janela", "F"),
        ("Desfazer", "Ctrl+Z"),
        ("Refazer", "Ctrl+J"),
        ("Aplicar recorte", "Ctrl+Y"),
        ("Redimensionar", "Ctrl+R"),
        ("Escala de cinza", "Ctrl+G"),
        ("Procurar na pasta", "Ctrl+F"),
        ("Imagem aleatória", "Ctrl+M"),
        ("Apresentação", "Ctrl+W"),
        ("Pausar / continuar apresentação", "F9"),
        ("Atalhos", "F1"),
        ("Alternar zoom entre centro e canto superior esquerdo", "C"),
    ];
    /// The rows of the F1 list, in display order.
    const F1_ROWS: &[(&str, &str)] = &[
        ("← / →", "Imagem anterior / próxima; com seleção, mover recorte"),
        ("↑ / ↓", "Mover imagem verticalmente; com seleção, mover recorte"),
        ("Espaço / Backspace", "Próxima / anterior"),
        ("Page Down / Page Up", "Rolar para baixo / cima; novo pressionamento no limite muda a imagem"),
        ("Ctrl + navegação", "Pular 5 imagens"),
        ("Ctrl + 0–9", "Avançar N (0 = 10); Shift inverte"),
        ("Ctrl+Home / Ctrl+End", "Primeira / última imagem"),
        ("+ ou = / −", "Ampliar / reduzir"),
        ("1–7", "Modos de ajuste, conforme menu Exibir"),
        ("Enter / F", "Tela cheia / janela"),
        ("Duplo clique esquerdo", "Tela cheia / janela"),
        ("T", "Mostrar / ocultar título da arte (tela cheia)"),
        ("Esc", "Cancelar seleção, sair da tela cheia ou fechar"),
        ("F2 / F6", "Renomear, incluindo extensão"),
        ("F5", "Recarregar imagem e pasta"),
        ("F7 / F8", "Mover / copiar arquivo"),
        ("Del / Shift+Del", "Lixeira / exclusão permanente, com confirmação"),
        ("F11", "Ocultar / mostrar cursor em tela cheia"),
        ("B / H / J / S / I", "Pintura: pincel / mão / correção localizada / carimbo / conta-gotas"),
        ("M ou V / C / G / T", "Pintura: selecionar e mover / recortar / balde de tinta / texto"),
        ("U / Shift+U", "Pintura: última forma / alternar entre formas"),
        ("Shift+J", "Pintura: alternar correção localizada / remover"),
        ("R", "Girar exibição 90° à direita"),
        ("L", "Girar exibição 90° à esquerda"),
        ("F12", "Painel de pintura"),
        ("I", "Informações da imagem"),
        ("P", "Preferências"),
        ("C", "Alternar zoom entre centro e canto superior esquerdo"),
        ("E", "Exportar JPEG"),
        ("W", "Exportar WebP"),
        ("Q", "Exportar PNG"),
        ("X", "Exportar JPEG XL"),
        ("Ctrl+P", "Imprimir"),
        ("Ctrl+O", "Abrir imagem"),
        ("Ctrl+S", "Salvar imagem"),
        ("Ctrl+A", "Selecionar / desselecionar tudo"),
        ("Enter / Ctrl+Y", "Aplicar recorte selecionado"),
        ("Ctrl+Shift+L", "Iniciar recorte JPEG sem perdas"),
        ("Ctrl + setas", "Redimensionar seleção proporcionalmente"),
        ("Shift + setas", "Mover seleção em passos maiores"),
        ("Alt + setas", "Alterar largura / altura da seleção"),
        ("Ctrl+Z / Ctrl+J", "Desfazer / refazer edições"),
        ("Ctrl+C / Ctrl+Insert", "Copiar imagem ou seleção"),
        ("Ctrl+V", "Colar como nova imagem"),
        (
            "Alt + arrastar botão direito",
            "Ajustar tamanho: pincel, carimbo e correção localizada; dureza: somente pincel",
        ),
        ("Ctrl+H", "Tamanho original"),
        ("Ctrl+G", "Escala de cinza"),
        ("Ctrl+R", "Redimensionar"),
        ("Ctrl+F", "Procurar na pasta"),
        ("Ctrl+M", "Imagem aleatória"),
        ("Ctrl+N", "Abrir em outra janela"),
        ("Ctrl+W", "Iniciar / parar apresentação"),
        ("F9", "Pausar / continuar apresentação"),
        ("Pause (Windows)", "Pausar apresentação; outra tecla continua"),
    ];
    fn remappable_shortcuts() -> impl Iterator<Item = &'static Shortcut> {
        SHORTCUTS.iter().filter(|shortcut| shortcut.remappable())
    }
    #[test]
    fn remappable_actions_keep_their_labels_defaults_and_order() {
        let actual: Vec<_> =
            remappable_shortcuts().map(|shortcut| (shortcut.label.unwrap(), shortcut.default)).collect();
        assert_eq!(actual, REMAPPABLE);
    }
    #[test]
    fn defaults_are_unique() {
        for (n, shortcut) in SHORTCUTS.iter().enumerate() {
            assert!(
                SHORTCUTS[..n].iter().all(|previous| previous.default != shortcut.default),
                "{} is listed twice",
                shortcut.default
            );
        }
        let bindings: Vec<_> =
            remappable_shortcuts().map(|shortcut| parse(shortcut.default).unwrap()).collect();
        for (n, binding) in bindings.iter().enumerate() {
            assert!(bindings[..n].iter().all(|previous| !same(*previous, *binding)));
        }
    }
    #[test]
    fn defaults_trigger_their_action() {
        // Defaults that `parse` does not read: egui names the Delete key "Delete", and the zoom-in
        // entry lists two keys.
        const UNPARSEABLE: [&str; 3] = ["Del", "Shift+Del", "+ / ="];
        let empty = BTreeMap::new();
        let mut skipped = Vec::new();
        for shortcut in SHORTCUTS.iter().filter(|shortcut| shortcut.action != Action::PaintPanel) {
            let Some((key, modifiers)) = parse(shortcut.default) else {
                assert!(UNPARSEABLE.contains(&shortcut.default), "{:?} does not parse", shortcut.default);
                skipped.push(shortcut.default);
                continue;
            };
            assert_eq!(action_for(key, modifiers, &empty), Some(shortcut.action), "{}", shortcut.default);
        }
        skipped.sort_unstable();
        let mut expected = UNPARSEABLE;
        expected.sort_unstable();
        assert_eq!(skipped, expected);
    }
    #[test]
    fn existing_remaps_apply() {
        let map = BTreeMap::from([
            ("Ctrl+S".to_owned(), "Alt+S".to_owned()),
            ("E".to_owned(), "Shift+E".to_owned()),
        ]);
        assert!(validate(&map));
        assert_eq!(action_for(Key::S, Modifiers::ALT, &map), Some(Action::Save));
        assert_eq!(action_for(Key::E, Modifiers::SHIFT, &map), Some(Action::ExportJpeg));
        assert_eq!(action_for(Key::S, Modifiers::COMMAND | Modifiers::CTRL, &map), None);
        assert_eq!(action_for(Key::E, Modifiers::NONE, &map), None);
        assert_eq!(action_for(Key::W, Modifiers::NONE, &map), Some(Action::ExportWebp));
    }
    #[test]
    fn invalid_remaps_fall_back_to_the_defaults() {
        let map = BTreeMap::from([("Ctrl+S".to_owned(), "Escape".to_owned())]);
        assert!(!validate(&map));
        assert_eq!(action_for(Key::S, Modifiers::COMMAND | Modifiers::CTRL, &map), Some(Action::Save));
    }
    #[test]
    fn help_lists_every_remappable_action() {
        for shortcut in remappable_shortcuts() {
            // F1 opens the list itself and has no row in it.
            if shortcut.action == Action::Help {
                continue;
            }
            assert!(
                HELP.iter().any(
                    |row| matches!(row, HelpRow::Keys(actions, _) if actions.contains(&shortcut.action))
                ),
                "{} has no row in the F1 list",
                shortcut.default
            );
        }
    }
    #[test]
    fn help_rows_are_the_f1_list() {
        let rows = help_rows();
        let rows: Vec<_> = rows.iter().map(|(keys, text)| (keys.as_str(), *text)).collect();
        assert_eq!(rows, F1_ROWS);
        for (keys, _) in HELP_ONLY {
            assert_eq!(
                HELP.iter().filter(|row| matches!(row, HelpRow::Only(k) if k == keys)).count(),
                1,
                "{keys}"
            );
        }
    }
    #[test]
    fn labels_follow_the_current_remaps() {
        set_current(&BTreeMap::from([("Ctrl+Y".to_owned(), "Alt+Y".to_owned())]));
        assert_eq!(label(Action::ApplyCrop), "Alt+Y");
        assert_eq!(label(Action::Confirm), "Enter");
        assert_eq!(label(Action::Copy), "Ctrl+C");
        assert_eq!(label(Action::Trash), "Del");
        assert_eq!(current_label("Enter / Ctrl+Y"), "Enter / Alt+Y");
        assert_eq!(labels(&[Action::Confirm, Action::ApplyCrop]), "Enter / Alt+Y");
        set_current(&BTreeMap::new());
        assert_eq!(label(Action::ApplyCrop), "Ctrl+Y");
    }
    #[test]
    fn jpeg_xl_uses_x_unless_an_existing_custom_binding_needs_it() {
        let mut map = BTreeMap::new();
        preserve_existing_x_shortcut(&mut map);
        assert!(validate(&map));
        assert!(same(remap(Key::X, Modifiers::NONE, &map).unwrap(), parse("X").unwrap()));

        map.insert("E".into(), "x".into());
        preserve_existing_x_shortcut(&mut map);
        assert!(validate(&map));
        assert!(same(remap(Key::X, Modifiers::NONE, &map).unwrap(), parse("E").unwrap()));
        assert!(same(remap(Key::D, Modifiers::NONE, &map).unwrap(), parse("X").unwrap()));
    }
    #[test]
    fn jpeg_uses_e_preserves_save_and_migrates_custom_bindings() {
        let mut map = BTreeMap::new();
        assert!(SHORTCUTS
            .iter()
            .any(|s| s.action == Action::ExportJpeg && s.default == "E" && s.remappable()));
        assert!(same(remap(Key::E, Modifiers::NONE, &map).unwrap(), parse("E").unwrap()));
        assert!(same(remap(Key::S, Modifiers::CTRL, &map).unwrap(), parse("Ctrl+S").unwrap()));
        map.insert("S".into(), "S".into());
        migrate_jpeg_shortcut(&mut map);
        assert!(map.is_empty());
        map.insert("S".into(), "Alt+K".into());
        migrate_jpeg_shortcut(&mut map);
        assert_eq!(map.get("E").map(String::as_str), Some("Alt+K"));
        assert!(validate(&map));
        assert!(same(remap(Key::K, Modifiers::ALT, &map).unwrap(), parse("E").unwrap()));
    }
    #[test]
    fn duplicates_reserved_keys_and_remap() {
        let mut map = BTreeMap::new();
        assert!(validate(&map));
        map.insert("I".into(), "Alt+K".into());
        assert!(validate(&map));
        assert!(same(remap(Key::K, Modifiers::ALT, &map).unwrap(), parse("I").unwrap()));
        assert!(remap(Key::I, Modifiers::NONE, &map).is_none());
        map.insert("P".into(), "Alt+K".into());
        assert!(!validate(&map));
        map.insert("P".into(), "Escape".into());
        assert!(!validate(&map));
    }
    #[test]
    fn alignment_shortcut_can_be_remapped_without_affecting_copy() {
        let mut map = BTreeMap::new();
        assert!(same(remap(Key::C, Modifiers::NONE, &map).unwrap(), parse("C").unwrap()));
        map.insert("C".into(), "Alt+K".into());
        assert!(validate(&map));
        assert!(same(remap(Key::K, Modifiers::ALT, &map).unwrap(), parse("C").unwrap()));
        assert!(remap(Key::C, Modifiers::NONE, &map).is_none());
        let (key, modifiers) = parse("Ctrl+C").unwrap();
        assert!(same(remap(key, modifiers, &map).unwrap(), (key, modifiers)));
    }
}
