//! Printing through the Shell "print" verb on a snapshot of the pages: a PNG for one page, a
//! multipage TIFF for several.
use super::super::{PrintPages, PrintProgress};
use std::{io::Write, sync::Mutex};
use tempfile::TempPath;

/// Snapshots handed to the Shell. The print dialog reads the file after `ShellExecuteW`
/// returns, so they stay on disk until [`release_print_files`] deletes them at exit.
static SNAPSHOTS: Mutex<Vec<TempPath>> = Mutex::new(Vec::new());

/// Deletes the snapshots written for printing. Called when the app exits.
pub fn release_print_files() {
    SNAPSHOTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Writes a snapshot of the pages on a worker thread, then asks for the print verb to be run on
/// the UI thread. The verb opens the Shell print dialog and needs no confirmation.
pub fn print(
    pages: PrintPages,
    _title: String,
    done: impl FnOnce(crate::error::Result<PrintProgress>) + Send + 'static,
) {
    std::thread::spawn(move || {
        done(snapshot(pages).map(|path| {
            PrintProgress::FinishOnUiThread(Box::new(move || {
                let result = open_dialog(&path);
                SNAPSHOTS.lock().unwrap_or_else(|e| e.into_inner()).push(path);
                result.map(|()| false)
            }))
        }))
    });
}

fn snapshot(mut pages: PrintPages) -> crate::error::Result<TempPath> {
    if pages.count == 1 {
        let file = tempfile::Builder::new().prefix("lumeview-print-").suffix(".png").tempfile()?;
        (pages.render)(0)?.save_with_format(file.path(), image::ImageFormat::Png)?;
        return Ok(file.into_temp_path());
    }
    let file = tempfile::Builder::new().prefix("lumeview-print-").suffix(".tif").tempfile()?;
    let mut writer = std::io::BufWriter::new(file.as_file());
    super::super::print_tiff::write_tiff(pages.count, pages.render, &mut writer)?;
    writer.flush()?;
    drop(writer);
    Ok(file.into_temp_path())
}

fn open_dialog(path: &std::path::Path) -> crate::error::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        UI::Shell::ShellExecuteW,
    };
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    });
    let verb: Vec<u16> = "print".encode_utf16().chain(Some(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    } as isize;
    if result <= 32 {
        return Err(crate::error::Error::Portal(format!(
            "Windows could not open the image print dialog (error {result})."
        )));
    }
    Ok(())
}
