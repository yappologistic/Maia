//! Icons of files and folders from the desktop's icon theme, so that they look as they do
//! everywhere else on it.

mod names;
mod service;
#[cfg(test)]
mod tests;
mod theme;

pub(crate) use service::Without;

pub use names::{DriveIcon, GenericNames, IconNames, SystemIcon, special_folders};
pub use service::{Icon, Icons, pixels_for};
pub use theme::{IconFolders, configured_theme};
