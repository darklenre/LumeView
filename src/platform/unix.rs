//! Linux and other Unix desktops: fontconfig, POSIX locale variables, X11 and Wayland windows.
pub use super::parent_window::{file_dialog, remember_parent};
use super::{fontconfig, print_portal, PrintPages, PrintProgress};
use crate::{backend::Format, save_dialog::Choice};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// User interface locale from the POSIX variables. `None` when unset or set to the C/POSIX locale.
pub fn system_locale() -> Option<String> {
    // POSIX precedence: LC_ALL overrides LC_MESSAGES, which overrides LANG. "C"/"POSIX" mean no preference.
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(value) = std::env::var(name).ok().filter(|v| !v.is_empty()) {
            if value == "C" || value == "POSIX" || value.starts_with("C.") {
                return None;
            }
            return Some(value);
        }
    }
    None
}

/// Fonts offered by the text tool as (family, file), resolved once per run.
pub fn text_fonts() -> Vec<(String, PathBuf)> {
    static FONTS: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    FONTS.get_or_init(resolve_text_fonts).clone()
}

/// Resolve sans, serif and monospace through fontconfig; distro font paths differ
/// (Debian: truetype/dejavu, Arch: TTF or noto), so fixed paths are only a fallback.
fn resolve_text_fonts() -> Vec<(String, PathBuf)> {
    let mut fonts: Vec<(String, PathBuf)> = Vec::new();
    for generic in ["sans-serif", "serif", "monospace"] {
        if let Some(font) = fontconfig::best_match(generic) {
            if !fonts.iter().any(|(_, p)| *p == font.path) {
                fonts.push((font.family, font.path));
            }
        }
    }
    if fonts.is_empty() {
        for dir in ["/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/TTF", "/usr/share/fonts/dejavu"] {
            for (name, file) in [
                ("DejaVu Sans", "DejaVuSans.ttf"),
                ("DejaVu Serif", "DejaVuSerif.ttf"),
                ("DejaVu Sans Mono", "DejaVuSansMono.ttf"),
            ] {
                let path = PathBuf::from(dir).join(file);
                if path.is_file() && !fonts.iter().any(|(n, _)| n == name) {
                    fonts.push((name.to_owned(), path));
                }
            }
        }
    }
    fonts
}

/// Fonts added after egui's built-in fonts as (file, face index): the best fontconfig match for
/// Japanese, Simplified Chinese and Korean, keeping only fonts that really cover the language
/// and skipping duplicates.
pub fn fallback_ui_fonts() -> Vec<(PathBuf, u32)> {
    let mut fonts: Vec<(PathBuf, u32)> = Vec::new();
    for lang in ["ja", "zh-cn", "ko"] {
        if let Some(font) = fontconfig::best_match(&format!(":lang={lang}")).filter(|f| f.covers(lang)) {
            let face = (font.path, font.index);
            if !fonts.contains(&face) {
                fonts.push(face);
            }
        }
    }
    fonts
}

/// Child processes need no console handling outside Windows.
pub fn hide_console(command: &mut Command) {
    let _ = command;
}

/// Makes the child process of `command` end when LumeView ends, even when LumeView is killed:
/// on Linux the kernel sends it SIGTERM. Elsewhere it is ended on a normal exit only.
pub fn end_with_parent(command: &mut Command) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: prctl is async-signal-safe and only changes the child's own death signal.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

/// Move a file without replacing an existing target. A byte-identical copy is published next to
/// the target with the source permissions, then the source is removed.
pub fn move_file_no_clobber(source: &Path, target: &Path) -> crate::error::Result<()> {
    let temporary = crate::publish::stage_in(source.parent().unwrap_or(Path::new(".")), "")?;
    std::fs::copy(source, temporary.path())?;
    let permissions = std::fs::metadata(source).ok().map(|m| m.permissions());
    crate::publish::publish(temporary, target, crate::publish::Collision::Refuse)?;
    if let Some(permissions) = permissions {
        let _ = std::fs::set_permissions(target, permissions);
    }
    Ok(std::fs::remove_file(source)?)
}

/// Whether Save opens a native dialog, without the format options of the in-app Save dialog.
pub const NATIVE_SAVE_DIALOG: bool = false;

/// Whether color controls open a system color dialog through [`pick_color`] instead of egui's
/// inline picker.
pub const NATIVE_COLOR_DIALOG: bool = false;

/// No system color dialog: `None`, and the caller shows egui's picker (never called here).
pub fn pick_color(_initial: [u8; 3]) -> Option<[u8; 3]> {
    None
}

/// Give a published file its final permissions: those of the file it replaced, else what direct
/// creation would give (0666 minus umask). Best effort.
pub fn apply_published_mode(dest: &Path, replaced: Option<std::fs::Permissions>) {
    use std::os::unix::fs::PermissionsExt;
    let permissions = replaced.unwrap_or_else(|| {
        let umask = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| s.lines().find_map(|l| l.strip_prefix("Umask:").map(|v| v.trim().to_owned())))
            .and_then(|v| u32::from_str_radix(&v, 8).ok())
            .unwrap_or(0o022);
        std::fs::Permissions::from_mode(0o666 & !umask)
    });
    let _ = std::fs::set_permissions(dest, permissions);
}

/// No native Save dialog: `None`, and the caller opens the in-app Save dialog.
pub fn native_save_dialog(
    path: Option<&Path>,
    format: Format,
    quality: u8,
) -> Option<crate::error::Result<Option<Choice>>> {
    let _ = (path, format, quality);
    None
}

/// Whether [`pause_key_down`] can report the Pause key.
/// Installed memory in bytes, from `/proc/meminfo`; `None` where it is not available.
pub fn total_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib = info.lines().find_map(|line| line.strip_prefix("MemTotal:"))?.trim().strip_suffix("kB")?;
    kib.trim().parse::<u64>().ok().map(|kib| kib * 1024)
}

/// Takes a screenshot through the XDG desktop portal and returns the saved file. With
/// `interactive`, the desktop lets the user choose the screen, a window or a region.
pub fn screenshot(interactive: bool) -> crate::error::Result<PathBuf> {
    use crate::error::Error;
    pollster::block_on(async {
        let request = ashpd::desktop::screenshot::Screenshot::request()
            .interactive(interactive)
            .modal(true)
            .send()
            .await
            .map_err(|_| Error::Message("Screenshots require xdg-desktop-portal."))?;
        let response = request.response().map_err(|error| match error {
            ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled) => {
                Error::Message("The screenshot was cancelled.")
            }
            other => Error::Portal(other.to_string()),
        })?;
        response.uri().to_file_path().map_err(|_| Error::Message("The screenshot is not a local file."))
    })
}

pub const PAUSE_KEY_AVAILABLE: bool = false;

/// The Pause key is not read outside Windows.
pub fn pause_key_down() -> bool {
    false
}

/// Prints the pages through the XDG Print portal. The portal's dialog opens on the calling (UI)
/// thread, attached to the main window; the pages are then rendered into a PDF and sent on a
/// worker thread. `done` receives `Finished`, with `confirm` false when the dialog or the job
/// was cancelled.
pub fn print(
    pages: PrintPages,
    title: String,
    done: impl FnOnce(crate::error::Result<PrintProgress>) + Send + 'static,
) {
    match print_portal::prepare(&title) {
        Ok(Some(prepared)) => {
            std::thread::spawn(move || {
                done(
                    print_portal::submit(pages, &title, prepared)
                        .map(|confirm| PrintProgress::Finished { confirm }),
                )
            });
        }
        Ok(None) => done(Ok(PrintProgress::Finished { confirm: false })),
        Err(e) => done(Err(e)),
    }
}

/// Printing leaves no files behind outside Windows.
pub fn release_print_files() {}

/// winit 0.30 implements file drag and drop on X11 but not on Wayland.
pub fn supports_file_drop(window: &impl HasWindowHandle) -> bool {
    !matches!(window.window_handle().map(|handle| handle.as_raw()), Ok(RawWindowHandle::Wayland(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fonts_resolve_through_fontconfig() {
        let fontconfig = std::process::Command::new("fc-match")
            .arg("sans-serif")
            .output()
            .is_ok_and(|o| o.status.success() && !o.stdout.is_empty());
        if !fontconfig {
            return;
        }
        let fonts = resolve_text_fonts();
        assert!(!fonts.is_empty(), "fontconfig is present but no font was resolved");
        assert!(fonts.iter().all(|(name, path)| !name.is_empty() && path.is_file()));
        assert!(fonts
            .iter()
            .all(|(_, path)| ab_glyph::FontArc::try_from_vec(std::fs::read(path).unwrap()).is_ok()));
    }
}
