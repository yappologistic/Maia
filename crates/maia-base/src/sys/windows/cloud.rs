//! Files whose content a service on the network keeps.

use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;

use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
};

/// Whether reading the file has it fetched first.
pub(crate) fn is_elsewhere(about: &Metadata) -> bool {
    let away = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    about.file_attributes() & away.0 != 0
}
