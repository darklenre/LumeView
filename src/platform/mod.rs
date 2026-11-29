//! Operating-system specific services behind a platform-neutral interface.
#[cfg(not(windows))]
pub mod fontconfig;
