//! Windows: attributes. Who may do what is in lists that no dialog of ours changes.

use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;

use super::Owned;

/// The attributes that mean something to a person, by their numbers.
const ATTRIBUTES: [(u32, &str); 7] = [
    (0x1, "Read-only"),
    (0x2, "Hidden"),
    (0x4, "System"),
    (0x800, "Compressed"),
    (0x4000, "Encrypted"),
    (0x1000, "Offline"),
    (0x40_0000, "In the cloud"),
];

/// Nobody's: files have no mode here.
pub fn owned(_: &Metadata) -> Owned {
    Owned::default()
}

/// The attributes it has.
pub fn rights(about: &Metadata) -> (&'static str, String) {
    let has = about.file_attributes();
    let names = ATTRIBUTES.iter().filter(|(bit, _)| has & bit != 0);
    let names: Vec<&str> = names.map(|(_, name)| *name).collect();
    let words = if names.is_empty() {
        "None".to_owned()
    } else {
        names.join(", ")
    };
    ("Attributes", words)
}

/// Nothing: what else there is takes asking for each file.
pub fn more(_: &Metadata, _: impl Fn(i64) -> String) -> Vec<(&'static str, String)> {
    Vec::new()
}

/// Everything can be run that has the name of a program.
#[cfg(any(test, feature = "pictures"))]
#[expect(clippy::unnecessary_wraps, reason = "the other systems can refuse")]
pub fn set_mode(_: &std::path::Path, _: u32) -> std::io::Result<()> {
    Ok(())
}
