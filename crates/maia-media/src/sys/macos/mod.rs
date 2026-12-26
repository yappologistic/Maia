//! macOS has a program for each, which can be shut in like any other.

pub(crate) mod facts;
pub(crate) mod pdf;
pub(crate) mod pictures;

use std::path::{Path, PathBuf};

#[expect(
    clippy::unnecessary_wraps,
    reason = "on another system there may be none"
)]
pub(crate) fn fonts(home: &Path, _: &Path) -> Option<PathBuf> {
    Some(home.join("Library/Fonts"))
}
