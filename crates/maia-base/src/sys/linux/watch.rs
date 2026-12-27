use std::ffi::OsStr;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::{Errno, ioctl_fionread};

use crate::watch::Told;

fn asked() -> WatchFlags {
    WatchFlags::CREATE
        | WatchFlags::DELETE
        | WatchFlags::MOVED_FROM
        | WatchFlags::MOVED_TO
        | WatchFlags::CLOSE_WRITE
        | WatchFlags::ATTRIB
        | WatchFlags::DELETE_SELF
        | WatchFlags::MOVE_SELF
        | WatchFlags::MODIFY
        | WatchFlags::ONLYDIR
}

/// Has the system tell what is done in folders.
#[derive(Debug)]
pub struct Watcher(OwnedFd);

impl Watcher {
    /// Watches nothing yet.
    pub fn new() -> io::Result<Self> {
        let flags = CreateFlags::CLOEXEC | CreateFlags::NONBLOCK;
        Ok(Self(inotify::init(flags)?))
    }

    /// Watches the folder at `path` too, and gives its number, which may be the one that it has
    /// by another path. Something may be told of it before this answers. A disk that does not
    /// answer keeps whoever asks.
    pub fn add(&self, path: &Path) -> io::Result<i32> {
        Ok(inotify::add_watch(&self.0, path, asked())?)
    }

    /// Lets go of the folder of this number.
    pub fn remove(&self, number: i32) {
        // It is gone by itself when its folder was removed.
        let _ = inotify::remove_watch(&self.0, number);
    }

    /// Waits until something is told, [`end`](Self::end) is called or `longest` has passed. An
    /// error means that nothing will be told any more.
    pub fn wait(
        &self,
        longest: Option<Duration>,
        tell: &mut dyn FnMut(Told<'_>),
    ) -> io::Result<()> {
        let longest = longest.and_then(|longest| Timespec::try_from(longest).ok());
        match poll(&mut [PollFd::new(&self.0, PollFlags::IN)], longest.as_ref()) {
            Ok(0) | Err(Errno::INTR) => return Ok(()),
            Ok(_) => {}
            Err(error) => return Err(error.into()),
        }
        let mut buffer = [MaybeUninit::uninit(); 16 << 10];
        let mut reader = inotify::Reader::new(&self.0, &mut buffer);
        loop {
            let event = match reader.next() {
                Ok(event) => event,
                Err(Errno::WOULDBLOCK) => return Ok(()),
                Err(error) => return Err(error.into()),
            };
            let events = event.events();
            if events.contains(ReadFlags::QUEUE_OVERFLOW) {
                tell(Told::Lost);
            } else if events.contains(ReadFlags::IGNORED) {
                tell(Told::Gone(event.wd()));
            } else if events.contains(ReadFlags::MOVE_SELF) {
                // It would be told of wherever it went, and is told to be gone after this.
                self.remove(event.wd());
            } else {
                let name = event.file_name();
                let name = name.map(|name| OsStr::from_bytes(name.to_bytes()));
                tell(Told::In(event.wd(), name));
            }
        }
    }

    /// Has whoever waits stop waiting.
    pub fn end(&self) {
        // Removing a watch sends an event.
        if let Ok(number) = inotify::add_watch(&self.0, "/", WatchFlags::ATTRIB) {
            self.remove(number);
        }
    }

    /// Whether nothing was told that nobody has taken yet, as far as the system says.
    pub fn is_quiet(&self) -> bool {
        ioctl_fionread(&self.0).unwrap_or(0) == 0
    }
}
