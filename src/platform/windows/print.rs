//! Printing through the Shell "print" verb on the image file.
use image::RgbaImage;
use std::sync::{Arc, Mutex};
use tempfile::TempPath;

/// Snapshots handed to the Shell. The print dialog reads the file after `ShellExecuteExW`
/// returns, so they stay on disk until the process exits.
static SNAPSHOTS: Mutex<Vec<TempPath>> = Mutex::new(Vec::new());

/// Writes a PNG snapshot of the image and opens the Shell print dialog for it, all on a worker
/// thread; `done` then receives `Ok(true)`.
pub fn print(
    image: Arc<RgbaImage>,
    title: String,
    done: impl FnOnce(crate::error::Result<bool>) + Send + 'static,
) {
    let _ = title;
    std::thread::spawn(move || done(snapshot(&image).and_then(open_dialog).map(|()| true)));
}

fn snapshot(pixels: &RgbaImage) -> crate::error::Result<TempPath> {
    let file = tempfile::Builder::new()
        .prefix("lumeview-print-")
        .suffix(".png")
        .tempfile()
        .map_err(|e| e.to_string())?;
    pixels.save_with_format(file.path(), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(file.into_temp_path())
}

/// Runs the "print" verb. The calling thread gets its own COM apartment, and the call waits for
/// the verb to finish (`SEE_MASK_NOASYNC`) so the thread does not end under the Shell.
fn open_dialog(snapshot: TempPath) -> crate::error::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW},
    };
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let verb: Vec<u16> = "print".encode_utf16().chain(Some(0)).collect();
    let file: Vec<u16> = snapshot.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.nShow = 1; // SW_SHOWNORMAL
    let ok = unsafe { ShellExecuteExW(&mut info) } != 0;
    let code = info.hInstApp as isize;
    SNAPSHOTS.lock().unwrap_or_else(|e| e.into_inner()).push(snapshot);
    if !ok || code <= 32 {
        return Err(format!("Windows could not open the image print dialog (error {code})."));
    }
    Ok(())
}
