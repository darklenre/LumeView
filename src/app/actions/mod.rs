//! Operations on the application state, triggered by menus, the toolbar, shortcuts and dialogs.

mod editing;
mod files;
mod image;
mod jpeg;
mod navigation;
mod pages;
mod selection;
mod view;
mod watch;

pub(crate) use files::BatchJob;
pub(crate) use jpeg::is_jpeg;
pub(crate) use view::FITS;
