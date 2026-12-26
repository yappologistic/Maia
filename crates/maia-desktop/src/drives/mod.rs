//! The disks and sticks of this computer: what lsblk says of them, and mounting, unmounting,
//! ejecting, unlocking and formatting them through udisks, which asks for a password itself
//! where one is needed.

mod act;
mod format;
mod read;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use maia_base::say;
use maia_base::tool::Tools;
use maia_base::work::{self, lock};

use crate::place::Kernel;
use crate::secret::Secret;
pub use format::{Filesystem, is_confirmed, label_for, suggested_label};
pub(crate) use read::octal;

/// A partition, a whole disk without any, or what an encrypted one holds once it is unlocked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drive {
    /// Its device, `/dev/sdb1`.
    pub device: String,
    /// The disk it is on.
    pub disk: Disk,
    /// The name it was given, often none.
    pub label: String,
    /// What it is formatted as, as lsblk writes it; empty when that is not known.
    pub filesystem: String,
    /// Its bytes.
    pub size: u64,
    /// Where it is mounted.
    pub mounts: Vec<PathBuf>,
    /// Whether it can be taken out: never one that the running system is on.
    pub removable: bool,
    /// Whether it is encrypted.
    pub encryption: Encryption,
}

/// A whole disk, with all that tells it from another one that is plugged in after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Disk {
    /// Its device, `/dev/sdb`.
    pub device: String,
    /// Its bytes.
    pub size: u64,
    /// Its maker's name for it.
    pub model: String,
    serial: String,
    /// The kernel's numbers for the device, `8:16`.
    number: String,
    /// The kernel counts disks as they come; this is its place. Kernels before 5.15 do not.
    sequence: String,
    /// It sits in a USB port or a card slot, or has a lid.
    external: bool,
    write_protected: bool,
    /// What else has a part of it: a RAID, a volume group, a ZFS pool.
    held: bool,
}

/// How an encrypted drive stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Encryption {
    /// It is not encrypted, or it is unlocked and what is inside is a drive of its own.
    #[default]
    None,
    /// It opens with a passphrase.
    Locked,
    /// This is what is inside of the encrypted device named here.
    Inside(String),
}

/// Whether the system runs from what is mounted here, so that it stays.
fn is_system(mount: &Path) -> bool {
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

impl Drive {
    /// Whether it is mounted anywhere.
    pub fn is_mounted(&self) -> bool {
        !self.mounts.is_empty()
    }

    /// Its label, or what it is and how large: "31 GB Volume", "Encrypted 512 GB".
    pub fn title(&self) -> String {
        if !self.label.trim().is_empty() {
            self.label.clone()
        } else if self.encryption == Encryption::Locked {
            format!("Encrypted {}", say::size(self.size))
        } else {
            format!("{} Volume", say::size(self.size))
        }
    }

    /// Whether it is worth showing while it is not mounted: it holds files, and it is not one
    /// of the small ones that systems keep for themselves.
    pub fn is_offered(&self) -> bool {
        /// Parts of something else, which cannot be mounted.
        const PARTS: [&str; 7] = [
            "swap",
            "crypto_LUKS",
            "LVM2_member",
            "linux_raid_member",
            "zfs_member",
            "BitLocker",
            "squashfs",
        ];
        let is_part = PARTS.contains(&self.filesystem.as_str());
        !self.is_mounted()
            && !self.filesystem.is_empty()
            && (self.encryption == Encryption::Locked || !is_part)
            && (self.removable || self.size >= 1 << 30)
    }

    /// Whether it is mounted somewhere that is no part of the system.
    pub fn can_unmount(&self) -> bool {
        self.is_mounted() && !self.mounts.iter().any(|mount| is_system(mount))
    }

    /// Whether it was unlocked and may be locked again.
    pub fn can_lock(&self) -> bool {
        matches!(self.encryption, Encryption::Inside(_))
            && (!self.is_mounted() || self.can_unmount())
    }

    /// Whether the disk it is on may be erased: one that sits in a port or a slot, and that
    /// the system does not run from.
    pub fn can_format(&self) -> bool {
        self.removable && self.disk.external
    }
}

/// The drive that is mounted at `folder`.
pub fn mounted_at<'a>(drives: &'a [Drive], folder: &Path) -> Option<&'a Drive> {
    drives
        .iter()
        .find(|drive| drive.mounts.iter().any(|mount| mount == folder))
}

/// What can be done with a drive.
#[derive(Clone, Debug)]
pub enum Act {
    /// Mount it where udisks puts it. Gives the folder.
    Mount,
    /// Unmount it, and lock it when it is what an encrypted drive holds.
    Unmount,
    /// Unmount and lock all that is on its disk, and turn that off or open its lid.
    Eject,
    /// Lock what an encrypted drive holds, unmounted first.
    Lock,
    /// Unlock an encrypted drive and mount what is inside. Gives the folder.
    Unlock(Secret),
    /// Erase the disk it is on and make it one partition.
    Format(Filesystem, String),
}

impl Act {
    /// The word for it: "mount", "eject".
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Mount => "mount",
            Self::Unmount => "unmount",
            Self::Eject => "eject",
            Self::Lock => "lock",
            Self::Unlock(_) => "unlock",
            Self::Format(..) => "format",
        }
    }

    /// Whether it is about everything on the disk.
    fn takes_the_disk(&self) -> bool {
        matches!(self, Self::Eject | Self::Format(..))
    }
}

/// Why the passphrase was not taken, word for word, so that it can be asked for again.
pub const WRONG_PASSPHRASE: &str = "Wrong passphrase";

/// Why a drive is not unmounted while a program has something on it open.
pub const IN_USE: &str = "A program still uses it";

/// Lists drives and does things with them. Clones know of each other's work.
#[derive(Clone, Debug)]
pub struct Drives {
    tools: Tools,
    /// The address of the system bus, for udisks.
    bus: String,
    /// `/sys/block`.
    sys: PathBuf,
    /// `/proc/self/mountinfo`.
    mountinfo: PathBuf,
    /// The devices that something is done with, each with its disk.
    busy: Arc<Mutex<Vec<(String, String)>>>,
}

/// The mark that something is done with a drive, taken off at the end also after a panic.
struct Busy(Drives, (String, String));

impl Drop for Busy {
    fn drop(&mut self) {
        let mut busy = lock(&self.0.busy);
        if let Some(at) = busy.iter().position(|entry| *entry == self.1) {
            busy.swap_remove(at);
        }
    }
}

impl Drives {
    /// The drives of this computer. `bus` is the address of the system bus: see
    /// [`system_address`](crate::dbus::system_address).
    pub fn new(tools: Tools, bus: String, kernel: &Kernel) -> Self {
        Self {
            tools,
            bus,
            sys: kernel.disks.clone(),
            mountinfo: kernel.mounts.clone(),
            busy: Arc::default(),
        }
    }

    /// Whether something is being done with this drive, or with its whole disk.
    pub fn is_busy(&self, drive: &Drive) -> bool {
        let busy = lock(&self.busy);
        busy.iter()
            .any(|(device, _)| *device == drive.device || *device == drive.disk.device)
    }

    /// Does `act` on a thread of its own and calls `done` there with a folder to show, if
    /// there is one, or why it did not work. The drive is busy from now on. Fails at once when
    /// it already was.
    pub fn begin(
        &self,
        drive: &Drive,
        act: Act,
        done: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
    ) -> Result<(), String> {
        let busy = self.take(drive, &act)?;
        let (drives, drive) = (self.clone(), drive.clone());
        let started = work::start("drive", move || {
            let result = drives.act(&drive, &act);
            drop(busy);
            done(result);
        });
        started
            .map(drop)
            .ok_or_else(|| "The system starts no more threads".into())
    }

    /// Marks the drive, or the whole disk, as busy.
    fn take(&self, drive: &Drive, act: &Act) -> Result<Busy, String> {
        let mut busy = lock(&self.busy);
        let whole = act.takes_the_disk();
        let disk = &drive.disk.device;
        let is_taken = |(device, on): &(String, String)| {
            *device == drive.device || device == disk || (whole && on == disk)
        };
        if busy.iter().any(is_taken) {
            return Err(format!("{} is busy", drive.title()));
        }
        let entry = if whole {
            (disk.clone(), disk.clone())
        } else {
            (drive.device.clone(), disk.clone())
        };
        busy.push(entry.clone());
        Ok(Busy(self.clone(), entry))
    }
}
