//! What only macOS does its own way.

pub(crate) mod drives;
use super::finder;
pub(crate) mod folders;
pub(crate) mod program;
pub(crate) mod shell;
pub(crate) mod update;

pub(crate) use super::unix::{action, door, print};

/// Pictures that the desktop shows, by their extension.
pub(crate) const WALLPAPERS: &[&str] = &["jpg", "jpeg", "png", "heic", "webp"];
