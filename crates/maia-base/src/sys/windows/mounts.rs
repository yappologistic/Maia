use std::path::PathBuf;

/// Where something is mounted below another disk. A disk in a folder is a link to it here, and
/// whoever deletes a folder takes links for what they are.
pub(crate) fn points() -> Vec<PathBuf> {
    Vec::new()
}
