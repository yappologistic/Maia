//! A program on a terminal of its own.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group};
use rustix::termios::{
    InputModes, OptionalActions, Winsize, tcgetattr, tcgetpgrp, tcsetattr, tcsetwinsize,
};

use super::super::system::process::End;
use super::super::system::terminal::{Bell, folder_of, open};
use super::process::own_terminal;
use crate::InFront;
use crate::tool::{Running, Tool};
use crate::work::{self, lock};

/// A terminal with a program on it. Every call can come from any thread, and only
/// [`wait`](Self::wait) waits.
#[derive(Debug)]
pub struct Terminal {
    ours: OwnedFd,
    /// Rings when the one that waits has something to look at besides the terminal.
    bell: Bell,
    end: End,
    /// The program, which leads the group of its number.
    leader: Option<Pid>,
    process: Mutex<Option<Running>>,
}

impl Terminal {
    /// Starts `tool` on a new terminal of `columns` and `rows`, as the leader of a session of its
    /// own.
    pub fn start(mut tool: Tool, columns: u16, rows: u16) -> io::Result<Self> {
        let (ours, theirs) = open()?;
        // Its line editing has to know that a character can be several bytes.
        if let Ok(mut modes) = tcgetattr(&theirs) {
            modes.input_modes |= InputModes::IUTF8;
            // Without it a deleted letter leaves half of itself, which is no reason to fail.
            let _ = tcsetattr(&theirs, OptionalActions::Now, &modes);
        }
        set_size(&ours, columns, rows)?;
        fcntl_setfl(&ours, fcntl_getfl(&ours)? | OFlags::NONBLOCK)?;
        let bell = Bell::new()?;
        let copy = || theirs.try_clone().map(Stdio::from);
        tool.command.stdin(copy()?).stdout(copy()?).stderr(copy()?);
        own_terminal(&mut tool.command, theirs);
        let process = tool.spawn()?;
        Ok(Self {
            ours,
            bell,
            end: End::of(&process.child),
            leader: i32::try_from(process.child.id())
                .ok()
                .and_then(Pid::from_raw),
            process: Mutex::new(Some(process)),
        })
    }

    /// Reads what the program printed. Gives [`io::ErrorKind::WouldBlock`] when that is nothing
    /// new, and no bytes once every program has closed the terminal.
    pub fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        match rustix::io::read(&self.ours, into) {
            // That is how Linux says it.
            Err(Errno::IO) => Ok(0),
            read => Ok(read?),
        }
    }

    /// Writes what the terminal takes now of the input for its programs, and says how much that
    /// was. Gives [`io::ErrorKind::WouldBlock`] when it takes nothing.
    pub fn write(&self, input: &[u8]) -> io::Result<usize> {
        Ok(rustix::io::write(&self.ours, input)?)
    }

    /// Tells its programs of another size.
    pub fn resize(&self, columns: u16, rows: u16) -> io::Result<()> {
        set_size(&self.ours, columns, rows)
    }

    /// Sleeps until there is something to read, a [`ring`](Self::ring), the end of the program,
    /// or room for input when some is `left`. Whether the program has ended.
    pub fn wait(&self, left: bool) -> io::Result<bool> {
        let mut events = PollFlags::IN;
        if left {
            events |= PollFlags::OUT;
        }
        let mut waits = vec![
            PollFd::new(&self.ours, events),
            PollFd::from_borrowed_fd(self.bell.wakes(), PollFlags::IN),
        ];
        let end = self.end.wakes();
        waits.extend(end.map(|end| PollFd::from_borrowed_fd(end, PollFlags::IN)));
        match poll(&mut waits, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
        let happened = |index: usize| {
            let wait = waits.get(index);
            wait.is_some_and(|wait| !wait.revents().is_empty())
        };
        if happened(1) {
            self.bell.quiet();
        }
        Ok(happened(2))
    }

    /// Ends the [`wait`](Self::wait) of another thread, or the next one.
    pub fn ring(&self) {
        self.bell.ring();
    }

    /// Who is in front: the program itself, or one that it started.
    pub fn in_front(&self) -> InFront {
        if tcgetpgrp(&self.ours).ok() == self.leader {
            InFront::Itself
        } else {
            InFront::Another
        }
    }

    /// The folder the program is in.
    pub fn folder(&self) -> Option<PathBuf> {
        folder_of(self.leader?)
    }

    /// Tells the program and the one in front that their terminal closed. The system does so too,
    /// but only once no thread holds our end any more. A shell takes a moment to go, so a thread
    /// waits for it, no longer than `patience`, and then kills it.
    pub fn close(&self, patience: Duration) {
        let Some(mut process) = lock(&self.process).take() else {
            return;
        };
        if !matches!(process.child.try_wait(), Ok(None)) {
            return;
        }
        let groups = [tcgetpgrp(&self.ours).ok(), self.leader];
        for group in groups.into_iter().flatten() {
            // It may have ended by itself in the meantime.
            let _ = kill_process_group(group, Signal::HUP);
        }
        work::start("terminal end", move || {
            const NAP: Duration = Duration::from_millis(20);
            let mut waited = Duration::ZERO;
            while waited < patience && matches!(process.child.try_wait(), Ok(None)) {
                std::thread::sleep(NAP);
                waited += NAP;
            }
            // Dropped, it is killed if it is still there.
            drop(process);
        });
    }
}

fn set_size(terminal: &impl AsFd, columns: u16, rows: u16) -> io::Result<()> {
    let size = Winsize {
        ws_row: rows,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    Ok(tcsetwinsize(terminal, size)?)
}
