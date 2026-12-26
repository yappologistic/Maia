use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

use rustix::fs::{MemfdFlags, memfd_create};
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, setpriority_process};

pub(crate) use super::super::unix::process::{Group, on_its_own};
use super::super::unix::process::{keep_open, own_session};

/// Prepares a program that ends when we do, however that comes about. One that is stopped
/// `gently` is asked to end, any other is killed.
pub(crate) fn ends_with_us(command: &mut Command, gently: bool) {
    let signal = if gently { Signal::TERM } else { Signal::KILL }.as_raw();
    // SAFETY: the closure runs between fork and exec, where only async-signal-safe calls are
    // allowed. `prctl` is a plain system call, and nothing here allocates or locks.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, signal) == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        });
    }
    own_session(command);
}

/// Gives the calling thread the lowest priority there is.
pub(crate) fn come_last() {
    // Threads have one each here. Without it the work is only a little less polite.
    let _ = setpriority_process(None, 19);
}

/// Bytes a program has read, by all its threads.
pub(crate) fn bytes_read(child: &Child, _: &Group) -> Option<u64> {
    let counts = std::fs::read_to_string(format!("/proc/{}/io", child.id())).ok()?;
    let count = counts.lines().find_map(|line| line.strip_prefix("rchar: "));
    count?.trim().parse().ok()
}

/// Becomes readable when a program ends. Kernels before 5.3 have none.
#[derive(Debug)]
pub(crate) struct End(Option<OwnedFd>);

impl End {
    pub(crate) fn of(child: &Child) -> Self {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        Self(pid.and_then(|pid| pidfd_open(pid, PidfdFlags::empty()).ok()))
    }

    pub(crate) fn wakes(&self) -> Option<BorrowedFd<'_>> {
        self.0.as_ref().map(AsFd::as_fd)
    }
}

/// What a program is given besides its arguments lives in the command here.
#[derive(Debug)]
pub(crate) struct Given;

impl Given {
    /// Gives `command` a file that holds `bytes`, as its next argument. It has no name, so nobody
    /// else finds it.
    pub(crate) fn to(command: &mut Command, bytes: &[u8]) -> io::Result<Self> {
        let mut file = File::from(memfd_create("given", MemfdFlags::CLOEXEC)?);
        file.write_all(bytes)?;
        command.arg(format!("/proc/self/fd/{}", file.as_raw_fd()));
        keep_open(command, file.into());
        Ok(Self)
    }
}
