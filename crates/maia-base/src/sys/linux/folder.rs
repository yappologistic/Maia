use std::ffi::{CStr, OsStr};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::Path;
use std::time::{Duration, SystemTime};

use rustix::fs::{
    AtFlags, FileType, FsWord, OFlags, RawDir, Stat, Statx, StatxAttributes, StatxFlags, fstatfs,
    stat, statfs, statx, syncfs,
};
use rustix::io::Errno;

pub use super::super::unix::folder::Folder;
use super::super::unix::folder::kind;
pub(crate) use super::super::unix::folder::{about, about_at, id_of, name};
use crate::folder::{About, Id, Kind, Medium, Rights};
use crate::time;

/// How to open a folder only for what is in it, where the system has that.
pub(crate) const WITHOUT_READING: Option<OFlags> = None;

/// How a name is looked at: itself, and without having anything mounted there.
pub(crate) const LOOK: AtFlags = AtFlags::SYMLINK_NOFOLLOW.union(AtFlags::NO_AUTOMOUNT);

/// Names the kernel hands over at a time; std asks for half as many.
const BUFFER: usize = 64 << 10;

pub(crate) type Buffer = Vec<MaybeUninit<u8>>;

/// Shows every name in `folder` with what it is.
pub(crate) fn read(
    folder: &Folder,
    buffer: &mut Buffer,
    mut found: impl FnMut(&[u8], Kind, Option<About>) -> io::Result<()>,
) -> io::Result<()> {
    buffer.resize(BUFFER, MaybeUninit::uninit());
    let mut names = RawDir::new(folder.as_fd(), buffer);
    while let Some(entry) = names.next() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        };
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let mut what = kind(entry.file_type());
        if what == Kind::Unknown {
            // Some file systems leave it out; then each file is asked.
            what = kind_at(folder.as_fd(), name).unwrap_or_default();
        }
        found(name.to_bytes(), what, None)?;
    }
    Ok(())
}

fn kind_at(folder: BorrowedFd<'_>, name: &CStr) -> Option<Kind> {
    let about = statx(folder, name, LOOK, StatxFlags::TYPE).ok()?;
    Some(kind(FileType::from_raw_mode(about.stx_mode.into())))
}

pub(crate) fn id(open: BorrowedFd<'_>) -> io::Result<Id> {
    let about = statx(open, c"", AtFlags::EMPTY_PATH, StatxFlags::INO)?;
    Ok(Id {
        disk: rustix::fs::makedev(about.stx_dev_major, about.stx_dev_minor),
        number: about.stx_ino.into(),
    })
}

pub(crate) fn size(folder: BorrowedFd<'_>, name: &OsStr) -> io::Result<(u64, Kind)> {
    let about = statx(folder, name, LOOK, StatxFlags::SIZE | StatxFlags::TYPE)?;
    let kind = kind(FileType::from_raw_mode(about.stx_mode.into()));
    Ok((about.stx_size, kind))
}

pub(crate) fn is_mounted(folder: BorrowedFd<'_>) -> bool {
    statx(folder, c"", AtFlags::EMPTY_PATH, StatxFlags::empty())
        .is_ok_and(|about| begins_a_disk(folder, &about))
}

/// Kernels before 5.8 do not say it. There a folder on another disk than the one above it counts,
/// as does one of which that cannot be told.
fn begins_a_disk(folder: BorrowedFd<'_>, about: &Statx) -> bool {
    if about
        .stx_attributes_mask
        .contains(StatxAttributes::MOUNT_ROOT)
    {
        return about.stx_attributes.contains(StatxAttributes::MOUNT_ROOT);
    }
    let disk = |of: &Statx| (of.stx_dev_major, of.stx_dev_minor);
    let above = statx(folder, c"..", AtFlags::empty(), StatxFlags::empty());
    !above.is_ok_and(|above| disk(&above) == disk(about))
}

/// Only names hide things here.
pub(crate) fn is_hidden(_: BorrowedFd<'_>) -> bool {
    false
}

/// No file system here says so.
pub(crate) fn is_away(_: BorrowedFd<'_>) -> bool {
    false
}

/// A folder has rights here, and nothing else keeps a program out.
pub(crate) fn kept_out(_: &io::Error) -> Option<&'static str> {
    None
}

pub(crate) fn flush(folder: BorrowedFd<'_>) -> io::Result<()> {
    Ok(syncfs(folder)?)
}

/// Linux counts links in 64 bits on Intel and AMD, and in 32 on ARM.
fn wide(count: impl Into<u64>) -> u64 {
    count.into()
}

pub(crate) fn from_stat(stat: &Stat) -> About {
    let at = |seconds, nanos: u64| {
        let whole = time::from_seconds(seconds);
        // Below a billion, whatever the disk says.
        whole
            .checked_add(Duration::from_nanos(nanos))
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    About {
        kind: kind(FileType::from_raw_mode(stat.st_mode)),
        id: Id {
            disk: stat.st_dev,
            number: stat.st_ino.into(),
        },
        size: u64::try_from(stat.st_size).unwrap_or(0),
        used: u64::try_from(stat.st_blocks)
            .unwrap_or(0)
            .saturating_mul(512),
        links: wide(stat.st_nlink),
        accessed: at(stat.st_atime, stat.st_atime_nsec),
        modified: at(stat.st_mtime, stat.st_mtime_nsec),
        changed: at(stat.st_ctime, stat.st_ctime_nsec),
        created: None,
        is_hidden: false,
        is_system: false,
        is_away: false,
        rights: Some(Rights {
            mode: stat.st_mode & 0o7777,
            user: stat.st_uid,
            group: stat.st_gid,
        }),
    }
}

pub(crate) fn medium(path: &Path) -> io::Result<Medium> {
    Ok(named(statfs(path)?.f_type))
}

pub(crate) fn medium_of(folder: BorrowedFd<'_>) -> io::Result<Medium> {
    Ok(named(fstatfs(folder)?.f_type))
}

/// Whether the disk is a program: sshfs, rclone, or a phone. The kernel does not tell it of a flush.
/// One that has a device, as for NTFS on a stick, has written to that, which the kernel flushes.
pub(crate) fn is_a_program(path: &Path) -> bool {
    const FUSE: FsWord = 0x6573_5546;
    statfs(path).is_ok_and(|disk| disk.f_type == FUSE)
        && stat(path).is_ok_and(|about| rustix::fs::major(about.st_dev) == 0)
}

fn named(kind: FsWord) -> Medium {
    match kind {
        0x9fa0            // proc
        | 0x6265_6572     // sysfs
        | 0x1cd1          // devpts
        | 0x0027_e0eb     // cgroup
        | 0x6367_7270     // cgroup2
        | 0x6462_6720     // debugfs
        | 0x7472_6163     // tracefs
        | 0x7363_6673     // securityfs
        | 0xcafe_4a11     // bpf
        | 0x6165_676c     // pstore
        | 0x6265_6570     // configfs
        | 0x6573_5543     // fusectl
        | 0xde5e_81e4     // efivarfs
        | 0x1980_0202     // mqueue
        | 0x0187          // autofs: entering it mounts things
        | 0x4249_4e4d     // binfmt_misc
        | 0x6e73_6673     // nsfs
        => Medium::System,
        0x6969            // NFS
        | 0x517b          // SMB
        | 0xff53_4d42     // CIFS
        | 0xfe53_4d42     // SMB 2
        | 0x5346_414f     // AFS
        | 0x00c3_6400     // Ceph
        | 0x564c          // NCP
        | 0x0102_1997     // 9P
        => Medium::Network,
        _ => Medium::Local,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_is_seen_where_the_kernel_does_not_say_it() {
        for (path, is_disk) in [("/proc", true), ("/proc/self", false)] {
            let folder = Folder::open(Path::new(path), true).unwrap();
            let empty = StatxFlags::empty();
            let mut about = statx(&folder, c"", AtFlags::EMPTY_PATH, empty).unwrap();
            assert_eq!(begins_a_disk(folder.as_fd(), &about), is_disk, "{path}");
            about.stx_attributes = StatxAttributes::empty();
            about.stx_attributes_mask = StatxAttributes::empty();
            assert_eq!(begins_a_disk(folder.as_fd(), &about), is_disk, "{path}");
        }
    }
}
