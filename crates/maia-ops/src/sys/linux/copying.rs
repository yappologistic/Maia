//! What only the kernel here does for a copy: files that share their bytes, copying inside the
//! kernel, and extended attributes (the person's tags and access lists among them).

use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::os::fd::BorrowedFd;
use std::path::Path;

use maia_base::files::open_plain;
use rustix::fs::{
    Advice, XattrFlags, copy_file_range, fadvise, fgetxattr, fgetxattr_query, flistxattr,
    flistxattr_query, fsetxattr, ioctl_ficlone,
};
use rustix::io::Errno;

pub(crate) use super::super::unix::copying::{Ways, copy_attributes, file, finish_folder};
use crate::copy::{Order, Purpose};

/// The most the names of a file's attributes may take; the kernel's own limit.
const MOST_NAMES: usize = 64 << 10;
/// The largest value the kernel stores.
const LARGEST_VALUE: usize = 64 << 10;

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

/// Opens the file at `path` so that reading it asks the disk: what is in memory would only say
/// what was meant to be written.
pub(crate) fn from_the_disk(path: &Path) -> io::Result<File> {
    let file = open_plain(path).ok_or(io::ErrorKind::NotFound)?;
    fadvise(&file, 0, None, Advice::DontNeed)?;
    Ok(file)
}

/// Copies extended attributes. Those the other disk cannot keep are left behind, and those of the
/// system's policy when it is a new file: a copy out of `~/.ssh` that kept its `SELinux` label
/// could be refused to the program that reads it in its new place, so it is labelled for the
/// folder it lands in, as with `cp`.
pub(crate) fn extended(from: BorrowedFd<'_>, to: BorrowedFd<'_>, purpose: Purpose) {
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
