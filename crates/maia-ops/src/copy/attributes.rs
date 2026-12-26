//! What a file is besides its bytes: permissions, dates, extended attributes (the person's tags
//! and access lists among them), and, for a move, its owner.

use std::ffi::CStr;
use std::io;
use std::os::fd::BorrowedFd;

use rustix::fs::{
    Gid, Mode, Stat, Timespec, Timestamps, Uid, XattrFlags, fchmod, fchown, fgetxattr,
    fgetxattr_query, flistxattr, flistxattr_query, fsetxattr, fstat, futimens,
};
use rustix::io::Errno;

/// The most the names of a file's attributes may take; the kernel's own limit.
const MOST_NAMES: usize = 64 << 10;
/// The largest value the kernel stores.
const LARGEST_VALUE: usize = 64 << 10;

/// Whether the result is a new file or the same one in another place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// A copy: a new file. The policy labels it for the folder it lands in, as with `cp`: a copy
    /// out of `~/.ssh` that kept its `SELinux` label could be refused to the program that reads it
    /// in its new place. So `security.*` stays behind.
    Copy,
    /// A move: it keeps everything the other disk can hold, as with `mv`.
    Move,
}

/// Gives `to` what `from` is, as far as its disk and our rights allow. `about` is `from`'s.
///
/// Only a failure to set the permissions counts: a file that was private must not become less so
/// in silence, while a disk without dates or attributes is an ordinary thing.
pub(crate) fn copy(
    from: BorrowedFd<'_>,
    to: BorrowedFd<'_>,
    about: &Stat,
    purpose: Purpose,
) -> io::Result<()> {
    // First of all, while the new file is still open to us alone.
    extended(from, to, purpose);
    let owned = purpose == Purpose::Move && give(to, about);
    permissions(to, about, owned)?;
    let times = times(about);
    let _ = futimens(to, &times);
    Ok(())
}

/// The dates of a file, to be set on another.
pub(crate) fn times(about: &Stat) -> Timestamps {
    // The kernel has the fractions as unsigned in one place and signed in another; they are
    // below a billion in both.
    Timestamps {
        last_access: Timespec {
            tv_sec: about.st_atime,
            tv_nsec: about.st_atime_nsec as _,
        },
        last_modification: Timespec {
            tv_sec: about.st_mtime,
            tv_nsec: about.st_mtime_nsec as _,
        },
    }
}

/// Hands a moved file to its owner, which only an administrator can. True when it is theirs.
fn give(to: BorrowedFd<'_>, about: &Stat) -> bool {
    let (user, group) = (Uid::from_raw(about.st_uid), Gid::from_raw(about.st_gid));
    let Ok(now) = fstat(to) else { return false };
    (now.st_uid == about.st_uid && now.st_gid == about.st_gid)
        || fchown(to, Some(user), Some(group)).is_ok()
}

fn permissions(to: BorrowedFd<'_>, about: &Stat, owned: bool) -> io::Result<()> {
    let mut mode = about.st_mode & 0o7777;
    if mode & 0o6000 != 0 && !owned {
        // "Run as the owner" on a file that now has another one would lend out the rights of
        // whoever made the copy.
        let now = fstat(to)?;
        if now.st_uid != about.st_uid {
            mode &= !0o4000;
        }
        if now.st_gid != about.st_gid {
            mode &= !0o2000;
        }
    }
    match fchmod(to, Mode::from_raw_mode(mode)) {
        // FAT and some network disks have no permissions of their own; every file there is as
        // the mount says, the new one too.
        Err(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL) => Ok(()),
        done => Ok(done?),
    }
}

/// Copies extended attributes. Those the other disk cannot keep are left behind.
fn extended(from: BorrowedFd<'_>, to: BorrowedFd<'_>, purpose: Purpose) {
    // Most files have none, and few have more than this.
    let mut few = [0_u8; 512];
    let mut many = Vec::new();
    let names: &[u8] = match flistxattr(from, &mut few[..]) {
        Ok(length) => few.get(..length).unwrap_or_default(),
        Err(Errno::RANGE) => {
            let size = flistxattr_query(from).unwrap_or(0).min(MOST_NAMES);
            many.resize(size, 0);
            match flistxattr(from, &mut many[..]) {
                Ok(length) => many.get(..length).unwrap_or_default(),
                Err(_) => return,
            }
        }
        Err(_) => return,
    };
    let mut value = Vec::new();
    for name in names.split_inclusive(|&byte| byte == 0) {
        if purpose == Purpose::Copy && name.starts_with(b"security.") {
            continue;
        }
        let Ok(name) = CStr::from_bytes_with_nul(name) else {
            continue;
        };
        let size = fgetxattr_query(from, name).unwrap_or(0).min(LARGEST_VALUE);
        value.resize(size, 0);
        if let Ok(length) = fgetxattr(from, name, &mut value[..])
            && let Some(value) = value.get(..length)
        {
            let _ = fsetxattr(to, name, value, XattrFlags::empty());
        }
    }
}

/// Copies the extended attributes of the file at `from` to the one at `to`, the `SELinux` label
/// too: for a program that writes a changed file anew and puts it in the old one's place.
pub fn copy_attributes(from: &std::fs::File, to: &std::fs::File) {
    use std::os::fd::AsFd;
    extended(from.as_fd(), to.as_fd(), Purpose::Move);
}
