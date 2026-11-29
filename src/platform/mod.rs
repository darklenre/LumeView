//! Operating-system specific services behind a platform-neutral interface. `unix` and `windows`
//! provide the same functions and constants; callers use them through this module.
#[cfg(not(windows))]
pub mod fontconfig;
#[cfg(not(windows))]
mod parent_window;
#[cfg(not(windows))]
mod print_portal;
#[cfg(any(windows, test))]
mod save_filter;
#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;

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

#[cfg(test)]
mod tests {
    #[test]
    fn name_matches_the_target() {
        assert_eq!(super::NAME, if cfg!(windows) { "windows" } else { "unix" });
    }
}
