//! Files whose content a service on the network keeps.

use std::fs::Metadata;
use std::os::macos::fs::MetadataExt;

/// The flag of a file without its content (`SF_DATALESS` in `sys/stat.h`).
const DATALESS: u32 = 0x4000_0000;

/// Whether reading the file has it fetched first.
pub(crate) fn is_elsewhere(about: &Metadata) -> bool {
    about.st_flags() & DATALESS != 0
}
