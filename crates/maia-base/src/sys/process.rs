use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::Command;

use rustix::process::Signal;

/// Has the child sent `signal` when the thread that starts it ends, however it ends.
pub(crate) fn end_with_us(command: &mut Command, signal: Signal) {
    let signal = signal.as_raw();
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
}

/// Has the child start with `file` open, under the number it has here.
pub(crate) fn keep_open(command: &mut Command, file: OwnedFd) {
    // SAFETY: as above, `fcntl` is async-signal-safe. The descriptor is owned by the closure, so it
    // is open whenever the closure runs, and only the child's copy of it changes.
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Has the child lead a session of its own, without a terminal.
pub(crate) fn own_session(command: &mut Command) {
    // SAFETY: as above, `setsid` is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Has the child lead a session of its own whose terminal is `terminal`.
pub(crate) fn own_terminal(command: &mut Command, terminal: OwnedFd) {
    // SAFETY: as above, `setsid` and `ioctl` are async-signal-safe. The descriptor is owned by
    // the closure, so it is open whenever the closure runs.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0 || libc::ioctl(terminal.as_raw_fd(), libc::TIOCSCTTY, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}
