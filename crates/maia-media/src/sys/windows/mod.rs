//! Windows has calls for them, and what it cannot read itself, codecs of its shop do.

pub(crate) mod facts;
pub(crate) mod pdf;
pub(crate) mod pictures;

use std::path::{Path, PathBuf};

/// A font is installed there by a note in the registry, which is not ours to write in.
pub(crate) fn fonts(_: &Path, _: &Path) -> Option<PathBuf> {
    None
}
