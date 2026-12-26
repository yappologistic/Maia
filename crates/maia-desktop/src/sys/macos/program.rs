use std::path::Path;

pub(crate) use crate::sys::unix::program::*;

/// Whether `file` has the mark of what came from the internet, by which macOS looks at it before
/// it is first opened.
pub(crate) fn is_from_the_internet(file: &Path) -> bool {
    let mut none = [0_u8; 0];
    rustix::fs::getxattr(file, c"com.apple.quarantine", &mut none).is_ok()
}
