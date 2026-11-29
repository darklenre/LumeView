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
