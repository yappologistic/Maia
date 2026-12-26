use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rustix::event::kqueue::{Event, EventFilter, EventFlags, ProcessEvents, kevent, kqueue};
use rustix::process::Pid;

use super::super::unix::process::own_session;
pub(crate) use super::super::unix::process::{Given, Group, on_its_own};

/// Prepares a program that is ended with us. The system has no way to do that when we crash.
pub(crate) fn ends_with_us(command: &mut Command, _gently: bool) {
    own_session(command);
}

/// Has the calling thread, what it reads from disks too, wait for all others.
pub(crate) fn come_last() {
    // SAFETY: the call takes numbers only, and is about this thread.
    let _ = unsafe { libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG) };
}

/// Bytes a program has read. The system counts only those that came from a disk.
pub(crate) fn bytes_read(_: &Child, _: &Group) -> Option<u64> {
    None
}

/// Becomes readable when a program ends. There is none for one that has ended already.
#[derive(Debug)]
pub(crate) struct End(Option<OwnedFd>);

impl End {
    pub(crate) fn of(child: &Child) -> Self {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        Self(pid.and_then(|pid| end_of(pid).ok()))
    }

    pub(crate) fn wakes(&self) -> Option<BorrowedFd<'_>> {
        self.0.as_ref().map(AsFd::as_fd)
    }
}

/// A queue that holds one event from the moment the process ends.
fn end_of(pid: Pid) -> io::Result<OwnedFd> {
    let queue = kqueue()?;
    let flags = ProcessEvents::EXIT;
    let filter = EventFilter::Proc { pid, flags };
    let event = Event::new(filter, EventFlags::ADD, std::ptr::null_mut());
    let none: &mut [Event] = &mut [];
    // SAFETY: the event names a process and no descriptor that could be closed too early.
    unsafe { kevent(&queue, &[event], none, Some(Duration::ZERO)) }?;
    Ok(queue)
}

/// Where a program finds the files it has open, by their numbers.
pub(crate) const OPEN_FILES: &str = "/dev/fd";

/// A file that nobody else finds: its name is taken away at once.
pub(crate) fn nameless() -> io::Result<File> {
    static MADE: AtomicU32 = AtomicU32::new(0);
    let number = MADE.fetch_add(1, Ordering::Relaxed);
    let name = format!("maia-{}-{number}.list", std::process::id());
    let path = std::env::temp_dir().join(name);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    std::fs::remove_file(path)?;
    Ok(file)
}
