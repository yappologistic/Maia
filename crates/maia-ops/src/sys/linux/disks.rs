//! Which disk is under a path, as sysfs has it.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use maia_base::mounts::{self, Mount};
use rustix::fs::{major, minor};

use crate::job::disks::{Disk, device_of};

/// The disks under `paths` by the names the kernel gives them (`nvme0n1`, `sda`), or the number of
/// a file system that is on none (`0:25`).
pub(crate) fn under<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Disk> {
    let mut devices: Vec<u64> = paths.into_iter().filter_map(device_of).collect();
    devices.sort_unstable();
    devices.dedup();
    if devices.is_empty() {
        return Vec::new();
    }
    let mounts = mounts::all();
    let name = |device: u64| disk((major(device), minor(device)), Path::new("/sys"), &mounts);
    devices.into_iter().map(name).collect()
}

/// Whether the disk turns.
pub(crate) fn turns(disk: &Disk) -> bool {
    let flag = Path::new("/sys/block").join(disk).join("queue/rotational");
    fs::read(flag).is_ok_and(|flag| flag.first() == Some(&b'1'))
}

/// The disk under device `(major, minor)`, found in the sysfs at `sys`. A partition is its disk,
/// and so is a mapped device on one (LUKS, LVM): two partitions of one drive share it. A file
/// system without a device of its own (a btrfs subvolume) is found by what its mount came from.
fn disk((major, minor): (u32, u32), sys: &Path, mounts: &[Mount]) -> Disk {
    let own = format!("{major}:{minor}");
    let start = if major == 0 {
        source_of(&own, mounts).map(|name| sys.join("class/block").join(name))
    } else {
        Some(sys.join("dev/block").join(&own))
    };
    start.and_then(|at| disk_under(sys, &at)).unwrap_or(own)
}

/// The block device a file system with the number `own` was mounted from, by its name in sysfs.
fn source_of(own: &str, mounts: &[Mount]) -> Option<OsString> {
    let source = Path::new(&mounts.iter().find(|mount| mount.number == own)?.device);
    let source = source.starts_with("/dev").then_some(source)?;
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
        let mounts = mounts::written(&f.write("mounts", MOUNTS));
        let name = |device| disk(device, &sys, &mounts);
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
}
