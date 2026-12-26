//! What only the system here does for a copy: files that share their bytes.

use std::fs::File;
use std::io;

use rustix::fs::{CloneFlags, fclonefileat, fstat};
use rustix::io::Errno;

pub(crate) use super::super::unix::copying::{Ways, file, finish_folder};
use crate::copy::Order;

/// Makes the file that is to be the copy. With `share`, true when it has all the bytes of the
/// other already, as both have the same place on the disk.
pub(crate) fn begin(order: &Order<'_>, share: bool) -> io::Result<(File, bool)> {
    let to = order.to;
    if share && !order.about.is_away && !is_locked(order.source) {
        match fclonefileat(order.source, to.folder, to.name, CloneFlags::NOFOLLOW) {
            Ok(()) => return Ok((to.folder.file(to.name)?, true)),
            Err(Errno::EXIST) => return Err(Errno::EXIST.into()),
            // This file may be the odd one.
            Err(Errno::INVAL | Errno::PERM | Errno::ACCESS | Errno::BUSY) => {}
            Err(_) => order.ways.never_share(),
        }
    }
    Ok((to.folder.new_private_file(to.name)?, false))
}

/// Whether the file is locked against every change. The other would be as well, and could not
/// get its name.
fn is_locked(file: &File) -> bool {
    // Immutable or only to be added to, for the person as for the system.
    const LOCKS: u32 = 0x2 | 0x4 | 0x2_0000 | 0x4_0000;
    fstat(file).is_ok_and(|about| about.st_flags & LOCKS != 0)
}

/// There is no copying inside the kernel but the sharing above.
pub(crate) fn range(_: &File, _: &File, _: u64, _: usize) -> rustix::io::Result<usize> {
    Err(Errno::NOSYS)
}
