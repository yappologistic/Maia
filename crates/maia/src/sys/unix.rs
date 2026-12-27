//! Linux and macOS: owners, groups, permissions, and numbers for files.

use std::fs::Metadata;
use std::os::unix::fs::{FileTypeExt, MetadataExt};

use maia_base::people;
use maia_base::say;

use super::Owned;

/// Whose the file is.
pub fn owned(about: &Metadata) -> Owned {
    Owned {
        mode: about.mode() & 0o7777,
        owner: about.uid(),
        group: about.gid(),
    }
}

/// Who may do what with it, and the name of that.
pub fn rights(about: &Metadata) -> (&'static str, String) {
    let mode = about.mode();
    let words = say::mode(mode, about.is_dir());
    let words = words.get(1..).unwrap_or(&words);
    let end = if about.file_type().is_socket() {
        " socket"
    } else {
        ""
    };
    ("Permissions", format!("{words} ({:o}){end}", mode & 0o7777))
}

/// What few people look for. `moment` writes seconds since 1970.
pub fn more(about: &Metadata, moment: impl Fn(i64) -> String) -> Vec<(&'static str, String)> {
    let device = about.dev();
    // The two halves of the number, as each system packs them.
    let (major, minor) = if cfg!(target_os = "macos") {
        (device >> 24 & 0xff, device & 0xff_ffff)
    } else {
        (
            (device >> 8 & 0xfff) | (device >> 32 & !0xfff),
            (device & 0xff) | (device >> 12 & 0xffff_ff00),
        )
    };
    vec![
        ("Changed", moment(about.ctime())),
        ("Owner", people::name(people::users(), about.uid())),
        ("Group", people::name(people::groups(), about.gid())),
        ("Links", say::number(about.nlink())),
        ("Inode", about.ino().to_string()),
        ("Device", format!("{major}:{minor}")),
        ("On disk", say::size(about.blocks().saturating_mul(512))),
    ]
}

/// Says who may do what with a file.
#[cfg(any(test, feature = "pictures"))]
pub fn set_mode(path: &std::path::Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}
