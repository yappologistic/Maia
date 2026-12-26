//! macOS and Windows keep snapshots of their disks too, and let only an administrator look into
//! them: `can::SNAPSHOTS` keeps this off the screen.

use std::path::Path;

use maia_base::mounts::Mount;

use crate::versions::{Found, Version};

/// Every copy of a file in the snapshots.
pub(crate) fn copies(_: &Path, _: &[Mount], _: &mut Found) -> Vec<Version> {
    Vec::new()
}
