//! What is mounted where, how full it is, and how fast it can be expected to be.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use maia_base::Wake;
use maia_base::work::{lock, start};
use serde::{Deserialize, Serialize};

/// The kernel's list of what this process sees mounted.
pub const TABLE: &str = "/proc/self/mountinfo";

/// Network file systems a person mounts on purpose, which are listed with the disks. rclone is how
/// Google Drive or an S3 bucket end up in a folder.
const SHOWN_NETWORK: [&str; 7] = [
    "fuse.sshfs",
    "fuse.rclone",
    "cifs",
    "smb3",
    "nfs",
    "nfs4",
    "davfs",
];
/// Everything that goes over a network.
const NETWORK: [&str; 18] = [
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "fuse.sshfs",
    "sshfs",
    "fuse.rclone",
    "davfs",
    "fuse.davfs2",
    "9p",
    "afs",
    "ceph",
    "glusterfs",
    "fuse.glusterfs",
    "fuse.gvfsd-fuse",
    "fuse.smbnetfs",
    "fuse.s3fs",
];
/// Where mounted disks are the system's own business.
const SYSTEM: [&str; 14] = [
    "/boot",
    "/efi",
    "/var",
    "/snap",
    "/.snapshots",
    "/srv",
    "/opt",
    "/usr",
    "/root",
    "/etc",
    "/nix",
    "/gnu",
    "/ostree",
    "/sysroot",
];
/// Where a mounted disk is always a person's.
const PERSONAL: [&str; 3] = ["/run/media", "/media", "/mnt"];

/// One mounted file system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    /// The device, or the address of a share.
    pub device: String,
    /// The folder it appears in.
    pub path: PathBuf,
    /// Its file system.
    pub kind: String,
    /// Whether all of the file system is there, or a volume of it, and not one of its folders
    /// that was made to appear in a second place.
    pub is_whole: bool,
    /// The number of the file system and the part of it that is there.
    source: (Vec<u8>, Vec<u8>),
}

impl Mount {
    /// Whether it is at the other end of a network, where asking for a file can take for ever.
    pub fn is_remote(&self) -> bool {
        NETWORK.contains(&self.kind.as_str())
    }
}

/// What kind of storage a folder is on, which decides what is worth reading there unasked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DriveKind {
    /// Quick to read anywhere.
    #[default]
    Ssd,
    /// Turning, so slow to jump about on.
    Hdd,
    /// At the other end of a network.
    Network,
}

/// Every mount in `table`, which has the form of [`TABLE`].
pub fn all(table: &Path) -> Vec<Mount> {
    let text = fs::read(table).unwrap_or_default();
    text.split(|&byte| byte == b'\n').filter_map(read).collect()
}

/// One line: `36 35 98:0 /part /mnt rw,noatime master:1 - ext4 /dev/root rw`. How many fields
/// there are before the dash differs.
fn read(line: &[u8]) -> Option<Mount> {
    let mut fields = line.split(|&byte| byte == b' ').skip(2);
    let (number, root, path) = (fields.next()?, fields.next()?, fields.next()?);
    let mut fields = fields.skip_while(|field| *field != b"-").skip(1);
    let (kind, device) = (fields.next()?, fields.next()?);
    let root = unescape(root);
    let options = fields.next().unwrap_or_default();
    // A volume of btrfs is a part of it that is mounted on its own.
    let volume = options
        .split(|&byte| byte == b',')
        .find_map(|option| option.strip_prefix(b"subvol="));
    Some(Mount {
        device: String::from_utf8_lossy(&unescape(device)).into_owned(),
        path: OsString::from_vec(unescape(path)).into(),
        kind: String::from_utf8_lossy(kind).into_owned(),
        is_whole: root == b"/" || volume.is_some_and(|volume| unescape(volume) == root),
        source: (number.to_vec(), root),
    })
}

/// The table has blanks and backslashes as three octal digits.
fn unescape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let digits = after.first_chunk::<3>().filter(|_| byte == b'\\');
        let value = digits.and_then(|digits| {
            let text = std::str::from_utf8(digits).ok()?;
            u8::from_str_radix(text, 8).ok()
        });
        if value.is_some() {
            rest = after.get(3..).unwrap_or_default();
        }
        out.push(value.unwrap_or(byte));
    }
    out
}

/// The mounts a person thinks of as drives, each once: the system's, other disks, what was
/// plugged in, and shares.
pub fn drives(table: &Path) -> Vec<Mount> {
    let mut shown: Vec<Mount> = Vec::new();
    for mount in all(table) {
        let below = |folders: &[&str]| folders.iter().any(|folder| mount.path.starts_with(folder));
        let is_share = SHOWN_NETWORK.contains(&mount.kind.as_str());
        let is_disk = mount.device.starts_with("/dev/") && !below(&SYSTEM);
        // Packed programs are mounted in this form, and nobody keeps files in it.
        let is_packed = mount.kind == "squashfs" && !below(&["/run/media", "/media"]);
        let is_own = mount.is_whole && !is_packed && (is_disk || below(&PERSONAL));
        let is_known = |known: &Mount| known.path == mount.path || known.source == mount.source;
        if (mount.path == Path::new("/") || is_share || is_own) && !shown.iter().any(is_known) {
            shown.push(mount);
        }
    }
    shown
}

/// Bytes in all and bytes free on the file system `path` is on. Asks it, so a dead share blocks.
pub fn space(path: &Path) -> Option<(u64, u64)> {
    let about = rustix::fs::statvfs(path).ok()?;
    Some((
        about.f_blocks * about.f_frsize,
        about.f_bavail * about.f_frsize,
    ))
}

/// The mount `path` is on: the one with the longest folder.
pub fn holding<'a>(mounts: &'a [Mount], path: &Path) -> Option<&'a Mount> {
    mounts
        .iter()
        // The last of several on one folder hides the others.
        .rev()
        .filter(|mount| path.starts_with(&mount.path))
        .max_by_key(|mount| mount.path.as_os_str().len())
}

/// What kind of storage `path` is on. Reads the disk's description, once for each.
pub fn kind_of(path: &Path) -> DriveKind {
    static KNOWN: LazyLock<Mutex<HashMap<u64, DriveKind>>> = LazyLock::new(Mutex::default);
    let Ok(about) = fs::metadata(path) else {
        return DriveKind::Ssd;
    };
    if let Some(&kind) = lock(&KNOWN).get(&about.dev()) {
        return kind;
    }
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mounts = all(Path::new(TABLE));
    let network = holding(&mounts, &real).is_some_and(Mount::is_remote);
    let kind = if network {
        DriveKind::Network
    } else {
        disk_kind(about.dev())
    };
    lock(&KNOWN).insert(about.dev(), kind);
    kind
}

fn disk_kind(device: u64) -> DriveKind {
    let (major, minor) = (rustix::fs::major(device), rustix::fs::minor(device));
    let disk = fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).unwrap_or_default();
    // A partition is described by the disk it is on.
    let turning = [Some(disk.as_path()), disk.parent()]
        .into_iter()
        .flatten()
        .find_map(|disk| {
            let text = fs::read_to_string(disk.join("queue/rotational")).ok()?;
            Some(text.trim() == "1")
        });
    if turning == Some(true) {
        DriveKind::Hdd
    } else {
        DriveKind::Ssd
    }
}

/// Kinds of storage by folder, for the frame: it never waits for a disk.
#[derive(Clone, Debug)]
pub struct DriveKinds {
    known: Arc<Mutex<HashMap<PathBuf, Option<DriveKind>>>>,
    generation: Arc<AtomicU64>,
    wake: Wake,
}

impl DriveKinds {
    /// Folders remembered; past it they are asked again.
    const MOST: usize = 4_096;

    /// None known. `wake` is called when more is.
    pub fn new(wake: Wake) -> Self {
        Self {
            known: Arc::default(),
            generation: Arc::default(),
            wake,
        }
    }

    /// What kind of storage `path` is on. Until that is known it counts as a network, where
    /// nothing is read unasked.
    pub fn of(&self, path: &Path) -> DriveKind {
        let mut known = lock(&self.known);
        if let Some(kind) = known.get(path) {
            return kind.unwrap_or(DriveKind::Network);
        }
        if known.len() >= Self::MOST {
            known.clear();
        }
        known.insert(path.to_path_buf(), None);
        drop(known);
        let (of, path) = (self.clone(), path.to_path_buf());
        start("drive kind", move || {
            let kind = kind_of(&path);
            lock(&of.known).insert(path, Some(kind));
            of.generation.fetch_add(1, Ordering::Relaxed);
            of.wake.wake();
        });
        DriveKind::Network
    }

    /// Changes whenever the kind of another drive is known.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of mounts for a test, which goes when it is read.
    fn table(name: &str, lines: &str) -> Vec<Mount> {
        let file = std::env::temp_dir().join(format!("maia-{name}-{}", std::process::id()));
        fs::write(&file, lines).unwrap();
        let mounts = drives(&file);
        fs::remove_file(&file).unwrap();
        mounts
    }

    fn places(mounts: &[Mount]) -> Vec<String> {
        let path = |mount: &Mount| mount.path.display().to_string();
        mounts.iter().map(path).collect()
    }

    #[test]
    fn a_person_sees_their_drives_and_not_the_systems() {
        let shown = table(
            "mounts",
            "\
28 1 0:20 /@ / rw shared:1 - btrfs /dev/sda2 rw,space_cache=v2,subvolid=256,subvol=/@
29 28 0:20 /@home /home rw shared:2 - btrfs /dev/sda2 rw,subvolid=257,subvol=/@home
30 28 8:1 / /boot/efi rw shared:3 - vfat /dev/sda1 rw
31 28 8:3 / /varied rw - ext4 /dev/sda3 rw
32 28 0:5 / /proc rw - proc proc rw
33 28 8:17 / /run/media/ann/My\\040Stick\\134 rw shared:4 master:2 - vfat /dev/sdb1 rw
34 28 8:17 / /run/media/ann/My\\040Stick\\134 rw - vfat /dev/sdb1 rw
35 28 0:50 / /home/ann/far rw - fuse.sshfs ann@host:/srv rw
36 28 0:51 / /mnt/ram rw - tmpfs tmpfs rw
broken
",
        );
        let stick = "/run/media/ann/My Stick\\";
        assert_eq!(
            places(&shown),
            ["/", "/home", "/varied", stick, "/home/ann/far", "/mnt/ram"]
        );
        let on = |path: &str| holding(&shown, Path::new(path)).unwrap();
        assert_eq!(on("/home/ann/far/x").kind, "fuse.sshfs");
        assert_eq!(on("/homes").path, Path::new("/"));
        assert!(space(Path::new("/")).is_some_and(|(all, free)| all >= free));
    }

    #[test]
    fn a_folder_that_appears_in_a_second_place_is_no_drive() {
        let shown = table(
            "bound",
            "\
28 1 0:20 /@/root / rw - overlay overlay rw
29 28 0:21 /@home /home rw - btrfs /dev/sda2 rw,subvol=/@home
30 28 0:21 /@home/ann/.config /home/ann/.config rw - btrfs /dev/sda2 rw,subvol=/@home
31 28 8:3 /ann/.local /home/ann/.local rw - ext4 /dev/sda3 rw
32 28 8:3 /volumes/db /mnt/db rw - ext4 /dev/sda3 rw
33 28 8:4 / /data rw - ext4 /dev/sda4 rw
34 28 8:4 / /mnt/data rw - ext4 /dev/sda4 rw
35 28 8:5 /etc/hosts /etc/hosts rw - ext4 /dev/sda5 rw
36 28 7:1 / /mnt/tools ro - squashfs /dev/loop1 ro
37 28 7:2 / /run/media/ann/Disc ro - squashfs /dev/loop2 ro
",
        );
        assert_eq!(
            places(&shown),
            ["/", "/home", "/data", "/run/media/ann/Disc"]
        );
    }
}
