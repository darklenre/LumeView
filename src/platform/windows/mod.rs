//! Windows: Win32 locale, fonts directory, Win32 windows.
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::path::PathBuf;

/// Platform name for diagnostics.
#[allow(dead_code)]
pub const NAME: &str = "windows";

/// User interface language of the Windows account as a locale name such as `pt-BR`.
pub fn system_locale() -> Option<String> {
    let mut locale = [0u16; 85];
    let length = unsafe {
        use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), locale.as_mut_ptr(), locale.len() as i32, 0)
    };
    (length > 1).then(|| String::from_utf16_lossy(&locale[..length as usize - 1]))
}

/// Fonts offered by the text tool as (family, file).
pub fn text_fonts() -> Vec<(String, PathBuf)> {
    let root = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into())).join("Fonts");
    vec![
        ("Arial".to_owned(), root.join("arial.ttf")),
        ("Times New Roman".to_owned(), root.join("times.ttf")),
        ("Consolas".to_owned(), root.join("consola.ttf")),
    ]
}

/// Fonts added after egui's built-in fonts as (file, face index); none on Windows.
pub fn fallback_ui_fonts() -> Vec<(PathBuf, u32)> {
    Vec::new()
}

/// File dialogs are created without a parent window on Windows.
pub fn remember_parent(source: &(impl HasWindowHandle + HasDisplayHandle)) {
    let _ = source;
}

/// A file dialog for the UI thread.
pub fn file_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new()
}

/// Win32 windows accept dropped files.
pub fn supports_file_drop(window: &impl HasWindowHandle) -> bool {
    let _ = window;
    true
}
