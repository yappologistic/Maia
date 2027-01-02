//! The drives of this computer as the window shows them: what is mounted, and what could be.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use maia_base::Wake;
use maia_base::mounts::{self, Mount};
use maia_base::names::shown;
use maia_base::say;
use maia_base::work::{self, lock};
use maia_desktop::devices::Snapshot;
use maia_desktop::drives::{Drive, Encryption, mounted_at};
use maia_media::icons::DriveIcon;
use maia_ui::icons;
use rune::Icon;

use crate::place;

/// What the disk is called that the system runs from.
const SYSTEM: &str = "System";

/// What a volume is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// What the system runs from.
    System,
    /// A disk that stays.
    Disk,
    /// One that comes out.
    Stick,
    /// Another computer.
    Share,
}

/// A drive, or a part of one, or a share that is mounted like one.
#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    /// What it is called.
    pub name: String,
    /// Its folder, or the path that stands for it while it has none.
    pub path: PathBuf,
    /// Its bytes and how many of them are free, when it is mounted and says so.
    pub room: Option<[u64; 2]>,
    /// Its file system, as people write it.
    pub system: String,
    /// What it is on.
    pub on: On,
    /// What can be done with it goes by this.
    pub drive: Option<Drive>,
}

impl Volume {
    /// Calls the disk of the system by the name that it has itself, as Finder does, or by what it is.
    /// True when that is another name than before.
    pub fn name_system(&mut self, by_its_own: bool) -> bool {
        if self.on != On::System {
            return false;
        }
        let own = self.drive.as_ref().map(|drive| drive.label.trim());
        let own = own.filter(|own| by_its_own && !own.is_empty());
        let name = own.unwrap_or(SYSTEM);
        let is_new = self.name != name;
        name.clone_into(&mut self.name);
        is_new
    }

    /// Whether it has a folder now.
    pub fn is_mounted(&self) -> bool {
        place::unmounted(&self.path).is_none()
    }

    /// Whether it asks for its passphrase first.
    pub fn is_locked(&self) -> bool {
        let drive = self.drive.as_ref();
        drive.is_some_and(|drive| drive.encryption == Encryption::Locked)
    }

    /// Its sign.
    pub fn icon(&self) -> &'static Icon {
        match self.on {
            _ if self.is_locked() => &icons::LOCK,
            On::System | On::Disk => &icons::HARD_DRIVE,
            On::Stick => &icons::USB,
            On::Share => &icons::SERVER,
        }
    }

    /// What the system would show for it. Nothing for one that is locked, which its icons do not
    /// say.
    pub fn system_icon(&self) -> Option<DriveIcon> {
        match self.on {
            _ if self.is_locked() => None,
            On::System | On::Disk => Some(DriveIcon::Fixed),
            On::Stick => Some(DriveIcon::Removable),
            On::Share => Some(DriveIcon::Network),
        }
    }

    /// "203 GB free", "31 GB, not mounted".
    pub fn about(&self) -> String {
        match (self.room, &self.drive) {
            (Some([_, free]), _) => format!("{} free", say::size(free)),
            (None, Some(drive)) if !self.is_mounted() => {
                let state = if self.is_locked() {
                    "locked"
                } else {
                    "not mounted"
                };
                format!("{}, {state}", say::size(drive.size))
            }
            (None, _) => String::new(),
        }
    }

    /// Where it is and what a press does, for whoever rests on it.
    pub fn help(&self) -> String {
        match (&self.drive, self.room) {
            (_, Some(room)) => {
                let [total, free] = room.map(say::size);
                format!("{}\n{free} free of {total}", shown(&self.path))
            }
            (Some(drive), None) if !self.is_mounted() => {
                let deed = if self.is_locked() { "unlock" } else { "mount" };
                format!("{}\nPress to {deed}", drive.device)
            }
            _ => shown(&self.path),
        }
    }

    /// "120 GB of 512 GB", or its size alone when it is not mounted.
    pub fn size(&self) -> String {
        match (self.room, &self.drive) {
            (Some([total, free]), _) => {
                let used = say::size(total.saturating_sub(free));
                format!("{used} of {}", say::size(total))
            }
            (None, Some(drive)) => say::size(drive.size),
            (None, None) => String::new(),
        }
    }
}

/// How full folders are. A share whose server has gone keeps whoever asks waiting for minutes,
/// so shares are asked on threads of their own.
#[derive(Clone)]
pub struct Rooms(Arc<Known>);

struct Known {
    /// The last answers of shares.
    shares: Mutex<HashMap<PathBuf, [u64; 2]>>,
    /// Shares that have not answered yet: none is asked twice at a time, so that there are never
    /// more threads than shares.
    asked: Mutex<HashSet<PathBuf>>,
    /// An answer came after it was waited for.
    late: AtomicBool,
    /// Whether what macOS could clear away counts as free, as it does for Finder.
    with_clearable: AtomicBool,
    wake: Wake,
}

/// How long a share may take before the others are shown without it.
const PATIENCE: Duration = Duration::from_millis(300);

impl Rooms {
    /// Nothing is known. `wake` hears of answers that came late.
    pub fn new(wake: Wake) -> Self {
        Self(Arc::new(Known {
            shares: Mutex::default(),
            asked: Mutex::default(),
            late: AtomicBool::new(false),
            with_clearable: AtomicBool::new(false),
            wake,
        }))
    }

    /// The bytes on the drive at `path`, and how many of them are free.
    fn of(&self, path: &Path, is_share: bool) -> Option<[u64; 2]> {
        #[cfg(any(test, feature = "pictures"))]
        if let Some(room) = lock(&self.0.shares).get(path).filter(|_| !is_share) {
            return Some(*room);
        }
        let ask = |path: &Path| mounts::space(path).map(|(total, free)| [total, free]);
        if !is_share {
            let counts = self.0.with_clearable.load(Ordering::Relaxed);
            let room = counts.then(|| mounts::space_with_clearable(path)).flatten();
            return room.map_or_else(|| ask(path), |(total, free)| Some([total, free]));
        }
        if lock(&self.0.asked).insert(path.to_owned()) {
            let (known, path) = (Arc::clone(&self.0), path.to_owned());
            let (send, answer) = channel();
            work::start("room of a share", move || {
                let room = ask(&path);
                if let Some(room) = room {
                    lock(&known.shares).insert(path.clone(), room);
                }
                lock(&known.asked).remove(&path);
                if send.send(()).is_err() && room.is_some() {
                    known.late.store(true, Ordering::Release);
                    known.wake.wake();
                }
            });
            let _ = answer.recv_timeout(PATIENCE);
        }
        lock(&self.0.shares).get(path).copied()
    }

    /// From now on free is what Finder calls available, or what is free now.
    pub fn count_clearable(&self, counts: bool) {
        self.0.with_clearable.store(counts, Ordering::Relaxed);
    }

    /// Whether a share has answered since this was asked last, too late to be shown.
    pub fn has_news(&self) -> bool {
        self.0.late.swap(false, Ordering::AcqRel)
    }

    /// Says how full a folder is that is not there.
    #[cfg(any(test, feature = "pictures"))]
    pub fn pretend(&self, path: &Path, room: [u64; 2]) {
        lock(&self.0.shares).insert(path.to_owned(), room);
    }
}

/// Every volume: those of `mounted` as they are there, then those of `snapshot` that could be mounted. Asks the disk.
pub fn volumes(snapshot: &Snapshot, mounted: Vec<Mount>, rooms: &Rooms) -> Vec<Volume> {
    let mounted = mounts::drives(mounted)
        .into_iter()
        .map(|mount| volume(mount, snapshot, rooms));
    let others = snapshot
        .drives
        .iter()
        .filter(|drive| drive.is_offered())
        .map(|drive| Volume {
            name: drive.title(),
            path: place::of_drive(&drive.device),
            room: None,
            system: system(&drive.filesystem),
            on: if drive.removable { On::Stick } else { On::Disk },
            drive: Some(drive.clone()),
        });
    mounted.chain(others).collect()
}

fn volume(mount: Mount, snapshot: &Snapshot, rooms: &Rooms) -> Volume {
    let drive = mounted_at(&snapshot.drives, &mount.path).cloned();
    let is_share = mount.is_remote || drive.is_none() && !mount.is_disk;
    let is_root = mount.path == Path::new("/");
    let label = drive.as_ref().map(|drive| drive.label.trim().to_owned());
    let name = match label {
        _ if is_root => SYSTEM.into(),
        Some(label) if !label.is_empty() => label,
        _ => place::name(&mount.path),
    };
    Volume {
        name,
        room: rooms.of(&mount.path, is_share && !is_root),
        system: system(&mount.kind),
        on: match &drive {
            _ if is_root => On::System,
            _ if is_share => On::Share,
            Some(drive) if drive.removable => On::Stick,
            _ => On::Disk,
        },
        path: mount.path,
        drive,
    }
}

/// What people call the file system that the kernel calls `kind`.
fn system(kind: &str) -> String {
    match kind {
        "vfat" | "msdos" => "FAT32",
        "exfat" => "exFAT",
        "ntfs" | "ntfs3" | "fuseblk" => "NTFS",
        "xfs" => "XFS",
        "btrfs" => "Btrfs",
        "zfs" => "ZFS",
        "f2fs" => "F2FS",
        "hfs" | "hfsplus" => "HFS+",
        "apfs" => "APFS",
        "iso9660" => "ISO 9660",
        "udf" => "UDF",
        "crypto_LUKS" => "Encrypted",
        "nfs" | "nfs4" => "NFS",
        "cifs" | "smb3" | "smbfs" => "SMB",
        "fuse.sshfs" => "SFTP",
        other => other.strip_prefix("fuse.").unwrap_or(other),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use maia_base::can;

    use super::*;

    fn drive(device: &str, mounts: &[&str]) -> Drive {
        Drive {
            device: device.into(),
            filesystem: "vfat".into(),
            size: 31 << 30,
            mounts: mounts.iter().map(PathBuf::from).collect(),
            removable: true,
            ..Drive::default()
        }
    }

    #[test]
    fn what_is_mounted_comes_first_and_what_could_be_after_it() {
        let folder = maia_testkit::TempFolder::new();
        let table = folder.path().join("mountinfo");
        let lines = "28 1 8:2 / / rw - ext4 /dev/sda2 rw\n\
                     29 28 8:17 / /run/media/ann/STICK rw - vfat /dev/sdb1 rw\n\
                     30 28 0:50 / /home/ann/far rw - fuse.sshfs ann@host:/srv rw\n";
        std::fs::write(&table, lines).unwrap();
        let locked = Drive {
            filesystem: "crypto_LUKS".into(),
            encryption: Encryption::Locked,
            ..drive("/dev/sdd1", &[])
        };
        let snapshot = Snapshot {
            drives: vec![
                Drive {
                    label: "Trip".into(),
                    ..drive("/dev/sdb1", &["/run/media/ann/STICK"])
                },
                drive("/dev/sdc1", &[]),
                locked,
            ],
            places: Vec::new(),
        };
        let rooms = Rooms::new(Wake::none());
        rooms.pretend(Path::new("/run/media/ann/STICK"), [100, 4]);
        let all = volumes(&snapshot, mounts::written(&table), &rooms);
        let said: Vec<_> = all
            .iter()
            .map(|volume| (volume.name.as_str(), volume.on, volume.system.as_str()))
            .collect();
        let size = say::size(31 << 30);
        let (plain, shut) = (format!("{size} Volume"), format!("Encrypted {size}"));
        let mounted = [
            ("System", On::System, "ext4"),
            ("Trip", On::Stick, "FAT32"),
            ("far", On::Share, "SFTP"),
        ];
        let unmounted = [
            (plain.as_str(), On::Stick, "FAT32"),
            (shut.as_str(), On::Stick, "Encrypted"),
        ];
        assert!(said.starts_with(&mounted), "{said:?}");
        // They are for those systems where Maia mounts drives.
        let expected: &[_] = if can::MOUNT { &unmounted } else { &[] };
        assert_eq!(said.get(mounted.len()..), Some(expected));
        let [system, trip, _, others @ ..] = &all[..] else {
            panic!("{all:?}");
        };
        assert!(system.is_mounted() && system.room.is_some());
        assert_eq!(trip.about(), "4 B free");
        assert_eq!(trip.size(), "96 B of 100 B");
        if !can::MOUNT {
            return;
        }
        let [unmounted, locked] = others else {
            panic!("{others:?}");
        };
        assert_eq!(unmounted.path, Path::new("maia:drive:/dev/sdc1"));
        assert_eq!(unmounted.about(), format!("{size}, not mounted"));
        assert_eq!(locked.about(), format!("{size}, locked"));
        assert_eq!(locked.icon().name, "LOCK");
    }

    #[test]
    fn a_share_with_a_letter_of_its_own_is_a_share() {
        let far = Mount {
            path: "/far".into(),
            is_whole: true,
            is_drive: true,
            is_remote: true,
            ..Mount::default()
        };
        let snapshot = Snapshot {
            drives: vec![drive("films", &["/far"])],
            places: Vec::new(),
        };
        let rooms = Rooms::new(Wake::none());
        // Its server may be gone, so it is asked for its room apart.
        rooms.pretend(Path::new("/far"), [100, 4]);
        let [volume] = &volumes(&snapshot, vec![far], &rooms)[..] else {
            panic!("one volume");
        };
        assert_eq!(volume.on, On::Share);
    }
}
