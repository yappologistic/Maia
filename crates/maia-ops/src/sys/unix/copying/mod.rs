//! One file into another, step by step: its bytes, what else is known of it, and its dates last.

mod content;
#[cfg(test)]
mod tests;

use std::fs::{File, FileTimes};
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::os::fd::{AsFd, BorrowedFd};

use maia_base::folder::{About, Folder, Rights};
use rustix::fs::{Gid, Mode, Uid, fchmod, fchown, fstat};
use rustix::io::Errno;

use super::super::system::copying as system;
use crate::copy::{Filled, Order, Purpose};

pub(crate) use content::Ways;

/// Copies one file. Whatever goes wrong, nothing is left of what was made.
pub(crate) fn file(order: &Order<'_>) -> io::Result<Filled> {
    let share = order.about.size > 0 && order.ways.may_share();
    // Never one that is there, nor through a link. Open to us alone until it is whole.
    let (target, shared) = system::begin(order, share)?;
    let filled = fill(order, &target, shared);
    if filled.is_err() {
        // The start of a file that looks like all of it is worse than none.
        drop(target);
        let _ = order.to.folder.remove_file(order.to.name);
    }
    filled
}

fn fill(order: &Order<'_>, target: &File, shared: bool) -> io::Result<Filled> {
    let (source, about) = (order.source, order.about);
    let filled = if shared {
        // A copy that is checked counts each byte twice, and these need no check.
        let times = if order.keys.is_some() { 2 } else { 1 };
        order.state.add_bytes(times * about.size);
        Filled::Shared
    } else {
        let mut hash = order.keys.map(BuildHasher::build_hasher);
        content::copy(
            source,
            target,
            about,
            order.ways,
            order.state,
            hash.as_mut(),
        )?;
        Filled::Written(hash.map(|hash| hash.finish()))
    };
    attributes(source, target, about, order.purpose)?;
    let dates = FileTimes::new().set_accessed(about.accessed);
    let _ = target.set_times(dates.set_modified(about.modified));
    if order.settle {
        target.sync_data()?;
    }
    Ok(filled)
}

/// Gives the folder `to` what `from` is besides what is in it. The dates come last, as whatever
/// else is done changes them.
pub(crate) fn finish_folder(
    from: &Folder,
    to: &Folder,
    about: &About,
    purpose: Purpose,
) -> io::Result<()> {
    let done = attributes(from, to, about, purpose);
    let _ = to.set_dates(about);
    done
}

/// Gives `to` what `from` is, as far as its disk and our rights allow. `about` is `from`'s.
///
/// Only a failure to set the permissions counts: a file that was private must not become less so
/// in silence, while a disk without dates or attributes is an ordinary thing.
fn attributes(from: &impl AsFd, to: &impl AsFd, about: &About, purpose: Purpose) -> io::Result<()> {
    let (from, to) = (from.as_fd(), to.as_fd());
    // First of all, while the new file is still open to us alone.
    system::extended(from, to, purpose);
    if let Some(rights) = about.rights {
        let owned = purpose == Purpose::Move && give(to, rights);
        permissions(to, rights, owned)?;
    }
    Ok(())
}

/// Hands a moved file to its owner, which only an administrator can. True when it is theirs.
fn give(to: BorrowedFd<'_>, rights: Rights) -> bool {
    let (user, group) = (Uid::from_raw(rights.user), Gid::from_raw(rights.group));
    let Ok(now) = fstat(to) else { return false };
    (now.st_uid == rights.user && now.st_gid == rights.group)
        || fchown(to, Some(user), Some(group)).is_ok()
}

fn permissions(to: BorrowedFd<'_>, rights: Rights, owned: bool) -> io::Result<()> {
    let mut mode = rights.mode;
    if mode & 0o6000 != 0 && !owned {
        // "Run as the owner" on a file that now has another one would lend out the rights of
        // whoever made the copy.
        let now = fstat(to)?;
        if now.st_uid != rights.user {
            mode &= !0o4000;
        }
        if now.st_gid != rights.group {
            mode &= !0o2000;
        }
    }
    match fchmod(to, Mode::from_raw_mode(mode as _)) {
        // FAT and some network disks have no permissions of their own; every file there is as
        // the mount says, the new one too.
        Err(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL) => Ok(()),
        done => Ok(done?),
    }
}

/// Copies the extended attributes of the file at `from` to the one at `to`, the label of the
/// system's policy too: for a program that writes a changed file anew and puts it in the old
/// one's place.
pub(crate) fn copy_attributes(from: &File, to: &File) {
    system::extended(from.as_fd(), to.as_fd(), Purpose::Move);
}
