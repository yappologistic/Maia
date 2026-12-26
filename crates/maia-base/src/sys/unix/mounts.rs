//! How full a disk is.

use std::io;
use std::path::Path;

/// Bytes in all and bytes free for this person.
pub(crate) fn space(path: &Path) -> io::Result<(u64, u64)> {
    let about = rustix::fs::statvfs(path)?;
    Ok((
        about.f_blocks.saturating_mul(about.f_frsize),
        about.f_bavail.saturating_mul(about.f_frsize),
    ))
}
