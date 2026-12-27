//! A program on a terminal of its own.

use std::ffi::{CStr, OsStr};
use std::io::{self, PipeReader, PipeWriter};
use std::mem::{MaybeUninit, size_of};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::Pid;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

use super::process::{pipe, turn};

pub use super::super::unix::terminal::Terminal;

/// Both ends of a new terminal: ours, and the one for programs.
pub(crate) fn open() -> io::Result<(OwnedFd, OwnedFd)> {
    let turn = turn();
    let ours = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    fcntl_setfd(&ours, FdFlags::CLOEXEC)?;
    drop(turn);
    grantpt(&ours)?;
    unlockpt(&ours)?;
    let name = ptsname(&ours, Vec::new())?;
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    let theirs = rustix::fs::open(name, flags, Mode::empty())?;
    Ok((ours, theirs))
}

/// The folder that the process `pid` is in.
pub(crate) fn folder_of(pid: Pid) -> Option<PathBuf> {
    let mut paths = MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
    let length = libc::c_int::try_from(size_of::<libc::proc_vnodepathinfo>()).ok()?;
    // SAFETY: what is asked for is of this type, and no more than its length is written.
    let written = unsafe {
        libc::proc_pidinfo(
            pid.as_raw_nonzero().get(),
            libc::PROC_PIDVNODEPATHINFO,
            0,
            paths.as_mut_ptr().cast(),
            length,
        )
    };
    if written != length {
        return None;
    }
    // SAFETY: it was written whole, and was made of zeros, which are a value of it, before that.
    let paths = unsafe { paths.assume_init() };
    let path = paths.pvi_cdir.vip_path.as_flattened();
    // SAFETY: these are as many bytes as the array has. It lives as long as they are looked at.
    let path = unsafe { std::slice::from_raw_parts(path.as_ptr().cast::<u8>(), path.len()) };
    let path = CStr::from_bytes_until_nul(path).ok()?;
    let path = PathBuf::from(OsStr::from_bytes(path.to_bytes()));
    path.is_absolute().then_some(path)
}

/// Readable from the moment it is rung until it is quiet again.
#[derive(Debug)]
pub(crate) struct Bell {
    wakes: PipeReader,
    rings: PipeWriter,
}

impl Bell {
    pub(crate) fn new() -> io::Result<Self> {
        let (wakes, rings) = pipe()?;
        for end in [wakes.as_fd(), rings.as_fd()] {
            fcntl_setfl(end, fcntl_getfl(end)? | OFlags::NONBLOCK)?;
        }
        Ok(Self { wakes, rings })
    }

    pub(crate) fn wakes(&self) -> BorrowedFd<'_> {
        self.wakes.as_fd()
    }

    pub(crate) fn ring(&self) {
        // It can only fail when it rings already, and very often so.
        let _ = rustix::io::write(&self.rings, &[0]);
    }

    pub(crate) fn quiet(&self) {
        // What is left after this only has it looked at once more.
        let _ = rustix::io::read(&self.wakes, &mut [0; 64]);
    }
}
