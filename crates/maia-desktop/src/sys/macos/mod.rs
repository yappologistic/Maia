//! What only macOS does its own way.

pub(crate) mod drives;
pub(crate) mod folders;
pub(crate) mod program;
pub(crate) mod shell;

pub(crate) use super::unix::{action, door, print};

/// How the files of a release for macOS end.
pub(crate) const INSTALLER: &str = ".dmg";

/// Pictures that the desktop shows, by their extension.
pub(crate) const WALLPAPERS: &[&str] = &["jpg", "jpeg", "png", "heic", "webp"];
