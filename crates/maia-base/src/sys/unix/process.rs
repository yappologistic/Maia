//! A program with all it started. It leads a session of its own, so that ending it ends what it
//! started too; the terminal Maia was started from is not its own.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use rustix::process::{Pid, Signal, kill_process_group};

use crate::tool::{Running, Tool};

/// A running program with all that it started.
#[derive(Debug)]
pub(crate) struct Group(Option<Pid>);

impl Group {
    /// That of a program which was started with [`own_session`].
    pub(crate) fn of(child: &Child) -> Self {
        Self(i32::try_from(child.id()).ok().and_then(Pid::from_raw))
    }

    fn signal(&self, signal: Signal) {
        if let Some(group) = self.0 {
            // It may have ended by itself in the meantime, which is no error here.
            let _ = kill_process_group(group, signal);
        }
    }

    /// Asks it to end.
    pub(crate) fn ask_to_end(&self) {
        self.signal(Signal::TERM);
    }

    /// Ends it.
    pub(crate) fn kill(&self) {
        self.signal(Signal::KILL);
    }

    /// Has it stand still.
    pub(crate) fn pause(&self) {
        self.signal(Signal::STOP);
    }

    /// Lets it go on.
    pub(crate) fn resume(&self) {
        self.signal(Signal::CONT);
    }
}

/// Has the child lead a session of its own, without a terminal.
pub(crate) fn own_session(command: &mut Command) {
    // SAFETY: the closure runs between fork and exec, where only async-signal-safe calls are
    // allowed. `setsid` is one, and nothing here allocates or locks.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Has the child outlive us, in a group of its own: Ctrl+C in the terminal Maia came from is not
/// for it.
pub(crate) fn on_its_own(command: &mut Command) {
    command.process_group(0);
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

#[allow(
    clippy::useless_conversion,
    clippy::allow_attributes,
    reason = "the number of the call has another type on macOS"
)]
/// Has the child lead a session of its own whose terminal is `terminal`.
fn own_terminal(command: &mut Command, terminal: OwnedFd) {
    // SAFETY: as above, `setsid` and `ioctl` are async-signal-safe. The descriptor is owned by
    // the closure, so it is open whenever the closure runs.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0
                || libc::ioctl(terminal.as_raw_fd(), libc::TIOCSCTTY.into(), 0) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

impl Tool {
    /// Starts it on the far end of a terminal, as the leader of a session of its own.
    pub fn start_in_terminal(mut self, terminal: OwnedFd) -> io::Result<Running> {
        let copy = || terminal.try_clone().map(Stdio::from);
        self.command.stdin(copy()?).stdout(copy()?).stderr(copy()?);
        own_terminal(&mut self.command, terminal);
        self.spawn()
    }
}
