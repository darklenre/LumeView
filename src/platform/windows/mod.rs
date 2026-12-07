//! Windows: Win32 locale, fonts directory, windows and dialogs, Shell Save dialog.
mod print;
mod save_dialog;

pub use print::{print, release_print_files};

use crate::{backend::Format, save_dialog::Choice};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// Captures every screen into a temporary PNG through PowerShell and returns its path. Windows
/// has no portal for choosing a region, so `interactive` captures the whole desktop too; Win+Shift+S
/// and Paste choose a region instead.
pub fn screenshot(_interactive: bool) -> crate::error::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("lumeview-screenshot-{}.png", std::process::id()));
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
         $b=[System.Windows.Forms.SystemInformation]::VirtualScreen; \
         $p=New-Object System.Drawing.Bitmap $b.Width,$b.Height; \
         $g=[System.Drawing.Graphics]::FromImage($p); \
         $g.CopyFromScreen($b.Left,$b.Top,0,0,$p.Size); \
         $p.Save('{}',[System.Drawing.Imaging.ImageFormat]::Png)",
        path.display().to_string().replace('\'', "''")
    );
    crate::backend::checked(crate::backend::command("powershell").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &script,
    ]))?;
    Ok(path)
}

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

/// Child processes are ended on a normal exit only on Windows.
pub fn end_with_parent(command: &mut Command) {
    let _ = command;
}

/// Move a file without replacing an existing target.
pub fn move_file_no_clobber(source: &Path, target: &Path) -> crate::error::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let from: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    // Unlike std::fs::rename, MoveFileW refuses to overwrite an existing file.
    if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

/// Whether Save opens a native dialog, without the format options of the in-app Save dialog.
pub const NATIVE_SAVE_DIALOG: bool = true;

/// Whether color controls open a system color dialog through [`pick_color`] instead of egui's
/// inline picker.
pub const NATIVE_COLOR_DIALOG: bool = true;

/// Common color dialog owned by the active window: `None` when cancelled.
pub fn pick_color(initial: [u8; 3]) -> Option<[u8; 3]> {
    use windows_sys::Win32::UI::{
        Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW},
        Input::KeyboardAndMouse::GetActiveWindow,
    };
    let mut custom = [0u32; 16];
    let mut dialog: CHOOSECOLORW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
    dialog.hwndOwner = unsafe { GetActiveWindow() };
    dialog.rgbResult = initial[0] as u32 | (initial[1] as u32) << 8 | (initial[2] as u32) << 16;
    dialog.lpCustColors = custom.as_mut_ptr();
    dialog.Flags = CC_FULLOPEN | CC_RGBINIT;
    if unsafe { ChooseColorW(&mut dialog) } == 0 {
        return None;
    }
    Some([dialog.rgbResult as u8, (dialog.rgbResult >> 8) as u8, (dialog.rgbResult >> 16) as u8])
}

/// Windows files keep the attributes the move gave them; there is no mode to apply.
pub fn apply_published_mode(dest: &Path, replaced: Option<std::fs::Permissions>) {
    let _ = (dest, replaced);
}

/// Whether [`pause_key_down`] can report the Pause key.
/// Installed memory in bytes.
pub fn total_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: MEMORYSTATUSEX is plain data, valid when zeroed; the call needs only its size set.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: `status` is a valid, writable MEMORYSTATUSEX.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullTotalPhys)
}

pub const PAUSE_KEY_AVAILABLE: bool = true;

/// Whether the Pause key is held, read from the keyboard state because egui has no Pause key.
pub fn pause_key_down() -> bool {
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x13) < 0 }
}

/// Shell Save As dialog with format filters and a quality selector. `Some(Ok(None))` when
/// cancelled.
pub fn native_save_dialog(
    path: Option<&Path>,
    format: Format,
    quality: u8,
) -> Option<crate::error::Result<Option<Choice>>> {
    Some(save_dialog::choose(path, format, quality))
}
