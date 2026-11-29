//! Windows: Win32 locale, fonts directory, Win32 windows.
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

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

/// Child processes start without a console window.
pub fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
}

/// Move a file without replacing an existing target.
pub fn move_file_no_clobber(source: &Path, target: &Path) -> crate::error::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let from: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    // Unlike std::fs::rename, MoveFileW refuses to overwrite an existing file.
    if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}
