use std::ffi::{CStr, OsStr};
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::path::Path;
use std::time::{Duration, SystemTime};

use rustix::fs::{AtFlags, Dir, FileType, OFlags, Stat, StatFs, fstat, fstatfs, statat, statfs};
use rustix::io::Errno;

pub use super::super::unix::folder::Folder;
use super::super::unix::folder::kind;
pub(crate) use super::super::unix::folder::{about, about_at, id_of, name};
use super::cloud;
use crate::folder::{About, Id, Kind, Medium, Rights};
use crate::time;

/// How to open a folder only for what is in it, where the system has that: `O_SEARCH`. The Trash is
/// one whose names are for few programs to read.
pub(crate) const WITHOUT_READING: Option<OFlags> = Some(OFlags::from_bits_retain(0x4000_0000));

/// How a name is looked at: itself, not what it leads to.
pub(crate) const LOOK: AtFlags = AtFlags::SYMLINK_NOFOLLOW;

/// The library has its own room for the names.
pub(crate) type Buffer = ();

/// Shows every name in `folder` with what it is.
pub(crate) fn read(
    folder: &Folder,
    _: &mut Buffer,
    mut found: impl FnMut(&[u8], Kind, Option<About>) -> io::Result<()>,
) -> io::Result<()> {
    for entry in Dir::read_from(folder)? {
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
            let about = statat(folder, name, LOOK);
            what = about.map_or(Kind::Unknown, |about| from_stat(&about).kind);
        }
        found(name.to_bytes(), what, None)?;
    }
    Ok(())
}

pub(crate) fn id(open: BorrowedFd<'_>) -> io::Result<Id> {
    Ok(from_stat(&fstat(open)?).id)
}

pub(crate) fn size(folder: BorrowedFd<'_>, name: &OsStr) -> io::Result<(u64, Kind)> {
    let about = from_stat(&statat(folder, name, LOOK)?);
    Ok((about.size, about.kind))
}

pub(crate) fn is_mounted(folder: BorrowedFd<'_>) -> bool {
    let disk = |about: rustix::io::Result<Stat>| about.ok().map(|about| about.st_dev);
    disk(fstat(folder)) != disk(statat(folder, c"..", LOOK))
}

pub(crate) fn is_hidden(folder: BorrowedFd<'_>) -> bool {
    fstat(folder).is_ok_and(|about| from_stat(&about).is_hidden)
}

/// A folder in iCloud whose contents were never here, or were taken away to make room.
pub(crate) fn is_away(folder: BorrowedFd<'_>) -> bool {
    fstat(folder).is_ok_and(|about| from_stat(&about).is_away)
}

unsafe extern "C" {
    fn fsync_volume_np(file: libc::c_int, how: libc::c_int) -> libc::c_int;
}

/// macOS asks once whether a program may see the desktop, the documents and such, and never again
/// after a no. It then refuses with another number than for the rights of a file.
pub(crate) fn kept_out(error: &io::Error) -> Option<&'static str> {
    (Errno::from_io_error(error) == Some(Errno::PERM)).then_some(
        "macOS keeps Maia out of it. That is changed in System Settings > Privacy & Security",
    )
}

pub(crate) fn flush(folder: BorrowedFd<'_>) -> io::Result<()> {
    /// Not only out of the memory of this computer but out of that of the disk too, and waited
    /// for.
    const WHOLE: libc::c_int = 0x01 | 0x02;
    // SAFETY: the descriptor is open through the call, which takes two numbers.
    match unsafe { fsync_volume_np(folder.as_raw_fd(), WHOLE) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub(crate) fn from_stat(stat: &Stat) -> About {
    /// `UF_HIDDEN`, as the library folder in a home has it.
    const HIDDEN: u32 = 0x8000;
    let at = |seconds, nanos| {
        let whole = time::from_seconds(seconds);
        // Below a billion, whatever the disk says.
        whole
            .checked_add(Duration::from_nanos(u64::try_from(nanos).unwrap_or(0)))
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    About {
        kind: kind(FileType::from_raw_mode(stat.st_mode)),
        id: Id {
            // Only compared, so its sign does not matter.
            disk: u64::from(stat.st_dev.cast_unsigned()),
            number: stat.st_ino.into(),
        },
        size: u64::try_from(stat.st_size).unwrap_or(0),
        used: u64::try_from(stat.st_blocks)
            .unwrap_or(0)
            .saturating_mul(512),
        links: stat.st_nlink.into(),
        accessed: at(stat.st_atime, stat.st_atime_nsec),
        modified: at(stat.st_mtime, stat.st_mtime_nsec),
        changed: at(stat.st_ctime, stat.st_ctime_nsec),
        created: Some(at(stat.st_birthtime, stat.st_birthtime_nsec)),
        is_hidden: stat.st_flags & HIDDEN != 0,
        is_system: false,
        is_away: cloud::is_away(stat.st_flags),
        rights: Some(Rights {
            mode: u32::from(stat.st_mode) & 0o7777,
            user: stat.st_uid,
            group: stat.st_gid,
        }),
    }
}

pub(crate) fn medium(path: &Path) -> io::Result<Medium> {
    Ok(named(&statfs(path)?))
}

pub(crate) fn medium_of(folder: BorrowedFd<'_>) -> io::Result<Medium> {
    Ok(named(&fstatfs(folder)?))
}

/// The system tells those of a flush too.
pub(crate) fn is_a_program(_: &Path) -> bool {
    false
}

fn named(disk: &StatFs) -> Medium {
    // SAFETY: the system ends the name with a nul within its field.
    let kind = unsafe { CStr::from_ptr(disk.f_fstypename.as_ptr()) };
    if matches!(kind.to_bytes(), b"devfs" | b"autofs") {
        Medium::System
    } else if disk.f_flags & libc::MNT_LOCAL.cast_unsigned() == 0 {
        Medium::Network
    } else {
        Medium::Local
    }
}
