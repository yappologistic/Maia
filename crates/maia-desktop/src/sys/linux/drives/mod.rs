//! What lsblk says of the disks, and what udisks does with them. It asks for a password itself
//! where one is needed.

mod act;
mod format;
mod read;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use maia_base::tool::Tools;

use crate::place::Kernel;
pub(crate) use read::octal;

/// What lists drives and does things with them.
#[derive(Clone, Debug)]
pub(crate) struct Means {
    tools: Tools,
    /// The address of the system bus, for udisks.
    bus: String,
    /// `/sys/block`.
    sys: PathBuf,
    /// `/proc/self/mountinfo`.
    mountinfo: PathBuf,
}

impl Means {
    pub(crate) fn new(tools: Tools, bus: String, kernel: &Kernel) -> Self {
        Self {
            tools,
            bus,
            sys: kernel.disks.clone(),
            mountinfo: kernel.mounts.clone(),
        }
    }
}

/// Whether the system runs from what is mounted here, so that it stays.
pub(crate) fn is_system(mount: &Path) -> bool {
    /// Also the media that systems which run without being installed start from.
    const TREES: [&str; 18] = [
        "/boot",
        "/efi",
        "/usr",
        "/var",
        "/opt",
        "/srv",
        "/root",
        "/nix",
        "/gnu",
        "/etc",
        "/sysroot",
        "/ostree",
        "/cdrom",
        "/run/archiso",
        "/run/live",
        "/run/initramfs",
        "/run/miso",
        "/lib/live",
    ];
    ["/", "/home", "[SWAP]"]
        .iter()
        .any(|place| mount == Path::new(place))
        || TREES.iter().any(|tree| mount.starts_with(tree))
}
