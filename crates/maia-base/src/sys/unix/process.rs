//! A program with all it started. It leads a session of its own, so that ending it ends what it
//! started too; the terminal Maia was started from is not its own.

use std::fs::File;
use std::io::{self, Seek, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

use super::super::process::{OPEN_FILES, nameless};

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

    /// Whether nothing of it runs any more.
    pub(crate) fn is_over(&self) -> bool {
        self.0
            .is_none_or(|group| test_kill_process_group(group).is_err())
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

/// A file without a name that a program is given. It has to be open here until the program starts.
#[derive(Debug)]
pub(crate) struct Given(File);

impl Given {
    /// Gives `command` a file that holds `bytes`, as its next argument after `before`.
    pub(crate) fn to(command: &mut Command, before: &str, bytes: &[u8]) -> io::Result<Self> {
        let mut file = nameless()?;
        file.write_all(bytes)?;
        // Where it is opened by its number, reading may go on where we stopped.
        file.rewind()?;
        command.arg(format!("{before}{OPEN_FILES}/{}", file.as_raw_fd()));
        Ok(Self(file))
    }

    /// Has `command` start with the file open, under the number it has here.
    pub(crate) fn keep_open(&self, command: &mut Command) {
        let number = self.0.as_raw_fd();
        // SAFETY: as above, `fcntl` is async-signal-safe. Only the child's copy of the descriptor
        // changes.
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(number, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
}

/// Has the child lead a session of its own whose terminal is `terminal`.
pub(crate) fn own_terminal(command: &mut Command, terminal: OwnedFd) {
    // SAFETY: both are a single call of the system, which is async-signal-safe. The descriptor is owned by
    // the closure, so it is open whenever the closure runs.
    unsafe {
        command.pre_exec(move || {
            rustix::process::setsid()?;
            Ok(rustix::process::ioctl_tiocsctty(&terminal)?)
        });
    }
}
