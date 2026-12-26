//! What a disk keeps of a file besides its bytes, name, dates and rights: extended attributes, the
//! person's tags and access lists among them.

use std::ffi::CStr;
use std::os::fd::BorrowedFd;

use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fsetxattr};
use rustix::io::Errno;

/// The most the names of a file's attributes may take; the kernel's own limit.
const MOST_NAMES: usize = 64 << 10;
/// The largest value the kernel stores.
const LARGEST_VALUE: usize = 64 << 10;

/// Copies them. Those the other disk cannot keep are left behind, and those of the
/// system's policy when it is a new file: a copy out of `~/.ssh` that kept its `SELinux` label
/// could be refused to the program that reads it in its new place, so it is labelled for the
/// folder it lands in, as with `cp`.
pub(crate) fn copy(from: BorrowedFd<'_>, to: BorrowedFd<'_>, moved: bool) {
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
        if !moved && name.starts_with(b"security.") {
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
