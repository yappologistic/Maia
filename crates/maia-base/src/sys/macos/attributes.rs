//! What a disk keeps of a file besides its bytes, name, dates and rights: extended attributes, with
//! what the Finder knows and the person's tags among them, and access lists.

use std::os::fd::{AsRawFd, BorrowedFd};

/// Copies them. Those the other disk cannot keep are left behind.
pub(crate) fn copy(from: BorrowedFd<'_>, to: BorrowedFd<'_>, _moved: bool) {
    let what = libc::COPYFILE_XATTR | libc::COPYFILE_ACL;
    // SAFETY: both are open through the call, which takes no state when that is null.
    unsafe { libc::fcopyfile(from.as_raw_fd(), to.as_raw_fd(), std::ptr::null_mut(), what) };
}
