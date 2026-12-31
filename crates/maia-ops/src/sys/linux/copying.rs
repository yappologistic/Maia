//! What only the kernel here does for a copy: files that share their bytes, and copying inside
//! the kernel.

use std::fs::File;
use std::io;
use std::os::fd::BorrowedFd;

use maia_base::folder::About;
use rustix::fs::{copy_file_range, ioctl_ficlone};
use rustix::io::Errno;

pub(crate) use super::super::unix::copying::{Ways, file, finish_folder};
use crate::copy::Order;

/// Makes the file that is to be the copy. With `share`, true when it has all the bytes of the
/// other already, as both have the same place on the disk.
pub(crate) fn begin(order: &Order<'_>, share: bool) -> io::Result<(File, bool)> {
    let target = order.to.folder.new_private_file(order.to.name)?;
    let mut shared = false;
    if share {
        match ioctl_ficlone(&target, order.source) {
            Ok(()) => shared = true,
            // This file may be the odd one (written to right now, not copied on write).
            Err(Errno::INVAL | Errno::PERM | Errno::TXTBSY | Errno::BUSY) => {}
            Err(_) => order.ways.never_share(),
        }
    }
    Ok((target, shared))
}

/// Copies up to `most` bytes from the place `at` inside the kernel.
pub(crate) fn range(from: &File, to: &File, at: u64, most: usize) -> rustix::io::Result<usize> {
    let (mut read, mut write) = (at, at);
    copy_file_range(from, Some(&mut read), to, Some(&mut write), most)
}

/// Whether a file that takes less room than it is long has holes in it, which the system then finds.
/// Of one that a disk squeezed it finds none.
pub(crate) fn can_have_holes(_: &File) -> bool {
    true
}

/// Nobody but the disk says when a file was made here.
pub(crate) fn made_when(_: BorrowedFd<'_>, _: &About) {}
