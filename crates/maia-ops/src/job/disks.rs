//! Which disk a path is on, so that jobs on one take turns, and whether it gains from being
//! given several files at once.

use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use maia_base::work::threads;
use rustix::fs::{major, minor};

/// The most files copied at once. Past this a solid-state disk and the kernel's locks on a folder
/// give nothing more.
const MOST_AT_ONCE: usize = 4;

/// A disk by the name the kernel gives it (`nvme0n1`, `sda`), or the number of a file system that
/// is on none (`0:25`).
pub(crate) type Disk = String;

/// The device of `path`, or of the nearest folder above it that exists.
pub(crate) fn device_of(path: &Path) -> Option<u64> {
    let there = |at: &Path| fs::symlink_metadata(at).ok();
    path.ancestors().find_map(there).map(|about| about.dev())
}

/// The disks under `paths`, each once.
pub(crate) fn disks_of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Disk> {
    let mut devices: Vec<u64> = paths.into_iter().filter_map(device_of).collect();
    devices.sort_unstable();
    devices.dedup();
    if devices.is_empty() {
        return Vec::new();
    }
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let name = |device: u64| disk((major(device), minor(device)), Path::new("/sys"), &mounts);
    let mut disks: Vec<Disk> = devices.into_iter().map(name).collect();
    disks.sort_unstable();
    disks.dedup();
    disks
}

/// How many files to copy at once on `disks`. A disk that turns is slowed by it, as its head
/// would go back and forth between them.
pub(crate) fn at_once(disks: &[Disk]) -> usize {
    let turns = |disk: &Disk| {
        let flag = Path::new("/sys/block").join(disk).join("queue/rotational");
        fs::read(flag).is_ok_and(|flag| flag.first() == Some(&b'1'))
    };
    if disks.iter().any(turns) {
        1
    } else {
        threads(MOST_AT_ONCE)
    }
}

/// The disk under device `(major, minor)`, found in the sysfs at `sys`. A partition is its disk,
/// and so is a mapped device on one (LUKS, LVM): two partitions of one drive share it. A file
/// system without a device of its own (a btrfs subvolume) is found by what its mount came from.
fn disk((major, minor): (u32, u32), sys: &Path, mounts: &str) -> Disk {
    let own = format!("{major}:{minor}");
    let start = if major == 0 {
        source_of(&own, mounts).map(|name| sys.join("class/block").join(name))
    } else {
        Some(sys.join("dev/block").join(&own))
    };
    start.and_then(|at| disk_under(sys, &at)).unwrap_or(own)
}

/// The block device a file system with the number `own` was mounted from, by its name in sysfs.
fn source_of(own: &str, mounts: &str) -> Option<OsString> {
    let of_device = |line: &&str| line.split(' ').nth(2) == Some(own);
    let line = mounts.lines().find(of_device)?;
    let source = line.split(" - ").nth(1)?.split(' ').nth(1)?;
    let source = Path::new(source).starts_with("/dev").then_some(source)?;
    // `/dev/mapper/root` is a link to `/dev/dm-0`, which is what sysfs calls it.
    let real = fs::canonicalize(source).unwrap_or_else(|_| PathBuf::from(source));
    real.file_name().map(ToOwned::to_owned)
}

fn disk_under(sys: &Path, device: &Path) -> Option<Disk> {
    /// LVM on LUKS on a partition is three. More than this goes in circles.
    const LEVELS: usize = 6;
    let mut at = fs::canonicalize(device).ok()?;
    for _ in 0..LEVELS {
        let below = fs::read_dir(at.join("slaves")).ok();
        let below = below.and_then(|all| all.flatten().map(|entry| entry.file_name()).min());
        let Some(below) = below else { break };
        at = fs::canonicalize(sys.join("class/block").join(below)).ok()?;
    }
    if at.join("partition").exists() {
        at.pop();
    }
    Some(at.file_name()?.to_string_lossy().into_owned())
}

/// A path as the kernel's mount table writes it: space, tab, newline and backslash as octal.
pub(crate) fn unescape(field: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(field.len());
    let mut rest = field;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let digits = after.get(..3).filter(|_| byte == b'\\');
        let octal = digits
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if let Some(octal) = octal {
            out.push(octal);
            rest = after.get(3..).unwrap_or_default();
        } else {
            out.push(byte);
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::fixture::Fixture;

    const MOUNTS: &str = "\
26 1 0:33 /@ / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,ssd,subvolid=256,subvol=/@
45 26 0:34 /@home /home rw,relatime shared:28 - btrfs /dev/nvme0n1p2 rw,ssd,subvol=/@home
48 26 259:1 / /boot rw,relatime shared:31 - vfat /dev/nvme0n1p1 rw,fmask=0137,dmask=0027
50 26 254:1 / /srv rw,relatime shared:33 - ext4 /dev/mapper/vg-srv rw
27 26 0:25 / /tmp rw,nosuid,nodev shared:14 - tmpfs tmpfs rw,size=16195776k
98 30 0:50 / /run/user/1000/gvfs rw,nosuid shared:244 - fuse.gvfsd-fuse gvfsd-fuse rw
101 26 8:1 / /run/media/me/STICK rw,nosuid,nodev,relatime shared:250 - vfat /dev/sda1 rw
";

    #[test]
    fn a_disk_is_the_drive_under_a_file_system() {
        let f = Fixture::new("disks");
        let sys = f.path("sys");
        let nvme = sys.join("devices/pci/nvme0/nvme0n1");
        let sda = sys.join("devices/pci/usb2/block/sda");
        let dm = |n: u8| sys.join(format!("devices/virtual/block/dm-{n}"));
        for (disk, part) in [
            (&nvme, "nvme0n1p1"),
            (&nvme, "nvme0n1p2"),
            (&nvme, "nvme0n1p3"),
            (&sda, "sda1"),
        ] {
            fs::create_dir_all(disk.join(part)).unwrap();
            fs::write(disk.join(part).join("partition"), "1\n").unwrap();
        }
        for folder in [
            dm(0).join("slaves"),
            dm(1).join("slaves"),
            sys.join("class/block"),
            sys.join("dev/block"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        let class =
            |name: &str, to: &Path| symlink(to, sys.join("class/block").join(name)).unwrap();
        class("nvme0n1p2", &nvme.join("nvme0n1p2"));
        class("nvme0n1p3", &nvme.join("nvme0n1p3"));
        class("dm-0", &dm(0));
        // LUKS on the third partition, LVM inside it.
        symlink(nvme.join("nvme0n1p3"), dm(0).join("slaves/nvme0n1p3")).unwrap();
        symlink(dm(0), dm(1).join("slaves/dm-0")).unwrap();
        for (number, to) in [
            ("259:1", nvme.join("nvme0n1p1")),
            ("259:3", nvme.join("nvme0n1p3")),
            ("254:0", dm(0)),
            ("254:1", dm(1)),
            ("8:1", sda.join("sda1")),
        ] {
            symlink(to, sys.join("dev/block").join(number)).unwrap();
        }
        let name = |device| disk(device, &sys, MOUNTS);
        for device in [(0, 33), (0, 34), (259, 1), (259, 3), (254, 0), (254, 1)] {
            assert_eq!(name(device), "nvme0n1", "{device:?}");
        }
        assert_eq!(name((8, 1)), "sda");
        assert_eq!(name((0, 25)), "0:25", "memory is no disk");
        assert_eq!(
            name((0, 50)),
            "0:50",
            "nor is something mounted by a program"
        );
        assert_eq!(name((0, 99)), "0:99", "nor what is mounted nowhere");
    }

    #[test]
    fn what_is_yet_to_be_made_is_on_the_disk_of_its_folder() {
        let f = Fixture::new("disk-of");
        let here = disks_of([f.root()]);
        assert_eq!(here.len(), 1);
        let to_be = f.path("not yet/made");
        assert_eq!(disks_of([to_be.as_path(), f.root()]), here);
        if let Some(far) = &f.far {
            assert_ne!(disks_of([far.as_path()]), here);
        }
    }

    #[test]
    fn a_mount_table_escapes_what_would_break_its_lines() {
        assert_eq!(
            unescape(br"/media/My\040Stick\134\011x\9"),
            Path::new("/media/My Stick\\\tx\\9")
        );
    }
}
