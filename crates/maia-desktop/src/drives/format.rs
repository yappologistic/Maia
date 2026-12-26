//! What a disk can be formatted as, and what is asked before that.

use super::Drive;

/// What a drive can be formatted as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filesystem {
    /// FAT32.
    Fat32,
    /// exFAT.
    Exfat,
    /// ext4.
    Ext4,
}

impl Filesystem {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Fat32, Self::Exfat, Self::Ext4];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fat32 => "FAT32",
            Self::Exfat => "exFAT",
            Self::Ext4 => "ext4",
        }
    }

    /// What it is good for, in a line.
    pub fn about(self) -> &'static str {
        match self {
            Self::Fat32 => "Read by almost everything; no file over 4 GB",
            Self::Exfat => "Big files; Windows, macOS, Linux, cameras and TVs",
            Self::Ext4 => "Linux only, with its permissions",
        }
    }

    /// The most letters in a label.
    pub fn longest_label(self) -> usize {
        match self {
            Self::Fat32 => 11,
            Self::Exfat => 15,
            Self::Ext4 => 16,
        }
    }
}

/// Letters that are the same in every filesystem's labels.
fn is_plain(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, ' ' | '-' | '_' | '.')
}

/// A label the way `filesystem` keeps it, FAT32 in capitals, or why it cannot be one.
pub fn label_for(filesystem: Filesystem, label: &str) -> Result<String, String> {
    let label = label.trim();
    let longest = filesystem.longest_label();
    if !label.chars().all(is_plain) {
        Err("Letters, digits, spaces, - _ and . only".into())
    } else if label.len() > longest {
        let name = filesystem.name();
        Err(format!("{name} labels are {longest} characters at most"))
    } else if filesystem == Filesystem::Fat32 {
        Ok(label.to_ascii_uppercase())
    } else {
        Ok(label.to_owned())
    }
}

/// The label a drive has now, as far as `filesystem` takes it.
pub fn suggested_label(drive: &Drive, filesystem: Filesystem) -> String {
    drive
        .label
        .chars()
        .filter(|&letter| is_plain(letter))
        .take(filesystem.longest_label())
        .collect()
}

/// Whether `typed` is the name that `drive` is shown by, which says that this one is meant.
pub fn is_confirmed(drive: &Drive, typed: &str) -> bool {
    typed.trim() == drive.title().trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_names_to_type() {
        use Filesystem::{Exfat, Ext4, Fat32};
        assert_eq!(label_for(Fat32, " photos 26 ").unwrap(), "PHOTOS 26");
        assert_eq!(label_for(Exfat, "Photos").unwrap(), "Photos");
        assert!(
            label_for(Fat32, "TWELVE CHARS").is_err() && label_for(Exfat, "TWELVE CHARS").is_ok()
        );
        assert!(label_for(Ext4, "a/b").is_err() && label_for(Exfat, "it's").is_err());
        let stick = Drive {
            label: "My \"USB\" 日本".into(),
            ..Drive::default()
        };
        assert_eq!(suggested_label(&stick, Exfat), "My USB ");
        assert!(is_confirmed(&stick, " My \"USB\" 日本 ") && !is_confirmed(&stick, "My USB"));
    }
}
