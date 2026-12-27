//! Files whose content a service on the network keeps.

use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;

use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
};

/// Whether reading the file has it fetched first.
pub(crate) fn is_elsewhere(about: &Metadata) -> bool {
    is_away(about.file_attributes())
}

/// The same by the attributes of a file or folder.
pub(super) fn is_away(attributes: u32) -> bool {
    let away = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
        // This one is only told along with the names of a folder.
        | FILE_ATTRIBUTE_RECALL_ON_OPEN;
    attributes & away.0 != 0
}
