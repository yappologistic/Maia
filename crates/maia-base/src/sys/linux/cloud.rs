//! Files whose content a service on the network keeps.

use std::fs::Metadata;

/// Whether reading the file has it fetched first. What such services keep is a disk of its own
/// here, which the settings for small pictures tell from others.
pub(crate) fn is_elsewhere(_: &Metadata) -> bool {
    false
}
