//! The main window as parent of system dialogs (file chooser, print). Without a parent the desktop
//! opens them as unrelated windows, which can appear behind LumeView while it waits for them.
//! The portal turns the handles into `x11:<xid>` or, on Wayland, an xdg-foreign export.
//! Active on Linux only; on Windows the dialogs are created without a parent.
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    WindowHandle,
};
use std::cell::Cell;

#[derive(Clone, Copy)]
pub struct ParentWindow {
    pub window: RawWindowHandle,
    pub display: RawDisplayHandle,
}

// Dialogs are opened from the UI thread only, where the handles were captured.
thread_local! { static PARENT: Cell<Option<ParentWindow>> = const { Cell::new(None) }; }

/// Called once from App::new with eframe's creation context.
pub fn remember(source: &(impl HasWindowHandle + HasDisplayHandle)) {
    #[cfg(not(windows))]
    if let (Ok(window), Ok(display)) = (source.window_handle(), source.display_handle()) {
        PARENT.set(Some(ParentWindow { window: window.as_raw(), display: display.as_raw() }));
    }
    #[cfg(windows)]
    let _ = source;
}

pub fn get() -> Option<ParentWindow> {
    PARENT.get()
}

/// A file dialog attached to the main window when its handles are known.
pub fn file_dialog() -> rfd::FileDialog {
    match get() {
        Some(parent) => rfd::FileDialog::new().set_parent(&parent),
        None => rfd::FileDialog::new(),
    }
}

impl HasWindowHandle for ParentWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the handle belongs to eframe's only window, which outlives every dialog call.
        Ok(unsafe { WindowHandle::borrow_raw(self.window) })
    }
}

impl HasDisplayHandle for ParentWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: as above, the display connection lives as long as the window.
        Ok(unsafe { DisplayHandle::borrow_raw(self.display) })
    }
}
