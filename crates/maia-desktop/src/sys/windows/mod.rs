//! What only Windows does its own way.

pub(crate) mod action;
pub(crate) mod door;
pub(crate) mod drives;
pub(crate) mod folders;
pub(crate) mod print;
pub(crate) mod program;
pub(crate) mod shell;

/// How the files of a release for Windows end.
pub(crate) const INSTALLER: &str = ".exe";

/// Pictures that the desktop shows, by their extension. Not every Windows knows WebP.
pub(crate) const WALLPAPERS: &[&str] = &["jpg", "jpeg", "png", "bmp"];
