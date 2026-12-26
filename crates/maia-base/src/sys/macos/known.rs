//! The folders everybody has, such as the one for documents.

use std::path::{Path, PathBuf};

use crate::paths::Known;

/// What the folder for films is called.
pub(crate) const FILMS: &str = "Movies";

/// They are always in the home folder, under names that no language changes.
pub(crate) fn folder(_: Known, _: &Path, _: &Path) -> Option<PathBuf> {
    None
}
