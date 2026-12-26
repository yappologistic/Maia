//! Where a file lies on its disk, which tells whether two files share it.

use std::fs::File;

/// The places of a file on its disk. The system does not say.
pub fn of(_: &File) -> Option<Vec<(u64, u64, u64)>> {
    None
}
