//! What the programs for archives print is what it seems, and their paths are those of the system.

use std::borrow::Cow;
use std::ffi::OsString;
use std::path::Path;

/// What `7z` is told whatever it does.
pub(crate) const SEVEN: &[&str] = &[];

pub(crate) fn printed(out: &[u8]) -> Cow<'_, [u8]> {
    out.into()
}

pub(crate) fn stored(path: &Path) -> OsString {
    path.into()
}
