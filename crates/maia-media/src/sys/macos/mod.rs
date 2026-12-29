//! macOS has a program for each, which can be shut in like any other.

pub(crate) mod facts;
pub(crate) mod pdf;
pub(crate) mod pictures;

use std::path::{Path, PathBuf};

use crate::icons::SystemIcon;
use crate::pixels::Pixels;

#[expect(
    clippy::unnecessary_wraps,
    reason = "on another system there may be none"
)]
pub(crate) fn fonts(home: &Path, _: &Path) -> Option<PathBuf> {
    Some(home.join("Library/Fonts"))
}

/// It could be asked, but nobody has written that.
pub(crate) fn icon(_: &SystemIcon, _: u32) -> Option<Pixels> {
    None
}

pub(crate) fn sign_fonts() -> Vec<PathBuf> {
    vec![]
}
