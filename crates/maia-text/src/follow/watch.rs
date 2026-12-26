//! Waiting for a file to change.

use std::ffi::{OsStr, OsString};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use rustix::io::Errno;

/// How often a file is looked at where the system does not tell of changes, as on some network
/// disks.
const LOOK: Duration = Duration::from_secs(1);

/// Ends the waiting from another thread. Clones are the same signal.
#[derive(Clone)]
pub(super) struct Stop(Arc<OwnedFd>);

/// What ended the waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    /// Something was done to the file.
    Changed,
    /// There is another file by this name.
    Replaced,
    /// Nobody wants to know any more.
    Stopped,
}

impl Stop {
    pub(super) fn new() -> Option<Self> {
        let flags = EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK;
        Some(Self(Arc::new(eventfd(0, flags).ok()?)))
    }

    pub(super) fn stop(&self) {
        let _ = rustix::io::write(&*self.0, &1_u64.to_ne_bytes());
    }

    /// Waits; `true` when it was told to stop meanwhile.
    pub(super) fn wait(&self, time: Duration) -> bool {
        let mut fds = [PollFd::new(&*self.0, PollFlags::IN)];
        let time = Timespec::try_from(time).ok();
        // A signal cuts the rest short, which does no harm.
        matches!(poll(&mut fds, time.as_ref()), Ok(ready) if ready > 0)
    }
}

/// Watches one path: the file it leads to, and the folders where that and the path itself have
/// their names, so that a new file is noticed too.
pub(super) struct Watch {
    path: PathBuf,
    /// What the file may be called in one of the folders.
    names: Vec<OsString>,
    notes: Option<OwnedFd>,
    stop: Stop,
}

impl Watch {
    pub(super) fn new(path: &Path, stop: Stop) -> Self {
        let flags = CreateFlags::CLOEXEC | CreateFlags::NONBLOCK;
        let mut watch = Self {
            path: path.to_owned(),
            names: Vec::new(),
            notes: inotify::init(flags).ok(),
            stop,
        };
        watch.renew();
        watch
    }

    pub(super) fn stop(&self) -> &Stop {
        &self.stop
    }

    /// Watches what the path leads to now. Call it before looking at the file, so that nothing
    /// that is done to it after that is missed.
    pub(super) fn renew(&mut self) {
        let Some(notes) = &self.notes else {
            return;
        };
        let real = self.path.canonicalize().ok();
        let is_same = real.as_deref() == Some(&self.path);
        let mut is_watched = true;
        self.names.clear();
        for path in [Some(&self.path), real.as_ref().filter(|_| !is_same)]
            .into_iter()
            .flatten()
        {
            let Some((folder, name)) = path.parent().zip(path.file_name()) else {
                continue;
            };
            self.names.push(name.to_owned());
            // Not every write to every file in the folder: some folders never rest.
            let flags = WatchFlags::CREATE | WatchFlags::MOVED_TO | WatchFlags::ONLYDIR;
            is_watched &= inotify::add_watch(notes, folder, flags).is_ok();
        }
        if let Some(real) = &real {
            let flags = WatchFlags::MODIFY | WatchFlags::CLOSE_WRITE | WatchFlags::ATTRIB;
            is_watched &= inotify::add_watch(notes, real, flags).is_ok();
        }
        if !is_watched {
            self.notes = None;
        }
    }

    /// Waits for the next change.
    pub(super) fn wait(&mut self) -> Event {
        let Some(notes) = &self.notes else {
            return if self.stop.wait(LOOK) {
                Event::Stopped
            } else {
                Event::Changed
            };
        };
        loop {
            let mut fds = [
                PollFd::new(&*self.stop.0, PollFlags::IN),
                PollFd::new(notes, PollFlags::IN),
            ];
            match poll(&mut fds, None) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(_) => return Event::Stopped,
            }
            if !fds[0].revents().is_empty() {
                return Event::Stopped;
            }
            if let Some(event) = read(notes, &self.names) {
                return event;
            }
        }
    }
}

/// Reads all there is, and says what of it is about the file.
fn read(notes: &OwnedFd, names: &[OsString]) -> Option<Event> {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(notes, &mut buffer);
    let mut found = None;
    while let Ok(event) = reader.next() {
        let of = match event.file_name() {
            // It is about a folder's entry.
            Some(name) => {
                let name = OsStr::from_bytes(name.to_bytes());
                names
                    .iter()
                    .any(|known| known == name)
                    .then_some(Event::Replaced)
            }
            None => Some(Event::Changed),
        };
        if found != Some(Event::Replaced) {
            found = of.or(found);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::Folder;

    #[test]
    fn only_what_is_done_to_the_file_ends_the_waiting() {
        let folder = Folder::new("watch");
        let path = folder.file("a.log", "x");
        let mut watch = Watch::new(&path, Stop::new().unwrap());
        let next = |watch: &Watch| read(watch.notes.as_ref().expect("it is watched"), &watch.names);
        let other = folder.file("b.log", "x");
        assert_eq!(next(&watch), None);
        fs::write(&path, "xy").unwrap();
        assert_eq!(watch.wait(), Event::Changed);
        fs::rename(&other, &path).unwrap();
        assert_eq!(watch.wait(), Event::Replaced);
        watch.stop().stop();
        assert_eq!(watch.wait(), Event::Stopped);
    }
}
