//! Operating-system specific services behind a platform-neutral interface. `unix` and `windows`
//! provide the same functions and constants; callers use them through this module.
#[cfg(not(windows))]
mod fontconfig;
#[cfg(not(windows))]
mod parent_window;
#[cfg(not(windows))]
mod print_portal;
#[cfg(any(windows, test))]
mod print_tiff;
#[cfg(any(windows, test))]
mod save_filter;
#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;

/// The pages of a print job: how many, and the function that renders page `n` (from 0). The
/// pages are rendered one at a time on a worker thread once the print dialog is confirmed.
pub struct PrintPages {
    pub count: usize,
    pub render: Box<dyn FnMut(usize) -> crate::error::Result<image::RgbaImage> + Send>,
}

/// How far printing has got when [`print`] reports back.
pub enum PrintProgress {
    /// Nothing more to do. `confirm` is true when the image was sent to the printer and the user
    /// should be told, false when the dialog or the job was cancelled.
    #[cfg_attr(windows, allow(dead_code))]
    Finished { confirm: bool },
    /// The last step must run on the UI thread. It returns like `Finished`'s `confirm`: whether
    /// to tell the user the image was sent.
    #[cfg_attr(not(windows), allow(dead_code))]
    FinishOnUiThread(Box<dyn FnOnce() -> crate::error::Result<bool> + Send>),
}

#[cfg(windows)]
pub use self::windows::*;
#[cfg(not(windows))]
pub use unix::*;
