use std::path::Path;

pub(crate) use crate::sys::unix::program::*;

/// Whether the folder at `path` is shown to people as one thing, as an application is.
pub(crate) fn is_package(path: &Path) -> bool {
    maia_base::own::desktop::opening::is_package(path)
}
