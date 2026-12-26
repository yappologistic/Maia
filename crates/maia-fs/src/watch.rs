//! Folders that are looked at, watched for changes through inotify. A burst of changes counts as
//! one.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::work::{Pool, lock, start};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::ioctl_fionread;

/// What is done to a folder that was quiet is told this soon: both halves of a new name are there
/// by then, and nobody sees a delay.
const FIRST: Duration = Duration::from_millis(5);
/// While a folder goes on changing, this long lies between two times that it is told.
const SETTLE: Duration = Duration::from_millis(100);
/// A folder on a disk that answers is watched long before this. Nobody waits longer for one on a
/// disk that does not.
const ANSWERS: Duration = Duration::from_millis(20);
/// Folders that are asked about at once. A disk that does not answer keeps one for each.
const AT_ONCE: usize = 8;
/// Files named as changed; past it only the folders are.
const MOST_FILES: usize = 4_096;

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

/// What changed since it was last asked.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Folders whose items changed.
    pub folders: Vec<PathBuf>,
    /// Files that changed, as far as they were named.
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Default)]
struct State {
    folders: HashMap<i32, PathBuf>,
    numbers: HashMap<PathBuf, i32>,
    /// Those that are to be watched.
    wanted: HashSet<PathBuf>,
    /// Those whose disks have not answered yet, and whether somebody went on without them.
    asking: HashMap<PathBuf, bool>,
    /// Watches that something happened to before it was known of which folder they are.
    early: HashSet<i32>,
    /// The folders that changed, and when that is to be told.
    changed: HashMap<PathBuf, Instant>,
    /// When a folder was told last, for as long as it matters.
    told: HashMap<PathBuf, Instant>,
    files: Vec<PathBuf>,
    ended: bool,
}

/// Watches a set of folders.
#[derive(Debug)]
pub struct Watch {
    inotify: Option<Arc<OwnedFd>>,
    state: Arc<Mutex<State>>,
    /// Told when a disk has answered.
    answered: Arc<Condvar>,
    asks: Pool,
    wake: Wake,
}

impl Watch {
    /// Watches nothing yet. `wake` is called when there is something to [`Watch::poll`]. A system without inotify to
    /// spare gives one that never sees any.
    pub fn new(wake: Wake) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let flags = CreateFlags::CLOEXEC | CreateFlags::NONBLOCK;
        let inotify = inotify::init(flags).ok().map(Arc::new);
        if let Some(inotify) = inotify.clone() {
            let (state, wake) = (Arc::clone(&state), wake.clone());
            start("watch", move || follow(&inotify, &state, &wake));
        }
        Self {
            inotify,
            state,
            answered: Arc::default(),
            asks: Pool::new("watched folders", AT_ONCE),
            wake,
        }
    }

    /// Watches exactly these folders from now on. One on a disk that does not answer is watched
    /// once it does, and counts as changed then.
    pub fn set(&self, wanted: &HashSet<PathBuf>) {
        let Some(inotify) = &self.inotify else { return };
        let mut state = lock(&self.state);
        state.wanted.clone_from(wanted);
        let State {
            numbers, folders, ..
        } = &mut *state;
        numbers.retain(|path, number| {
            let stays = wanted.contains(path);
            if !stays {
                // It is gone by itself when its folder was removed.
                let _ = inotify::remove_watch(&**inotify, *number);
                folders.remove(number);
            }
            stays
        });
        let is_new = |path: &&PathBuf| {
            !state.numbers.contains_key(*path) && !state.asking.contains_key(*path)
        };
        let new: Vec<PathBuf> = wanted.iter().filter(is_new).cloned().collect();
        if new.is_empty() {
            return;
        }
        for path in &new {
            state.asking.insert(path.clone(), false);
            let (inotify, path, wake) = (Arc::clone(inotify), path.clone(), self.wake.clone());
            let (state, answered) = (Arc::clone(&self.state), Arc::clone(&self.answered));
            self.asks.run(move || {
                let number = inotify::add_watch(&*inotify, &path, asked()).ok();
                if lock(&state).answer(&inotify, path, number) {
                    wake.wake();
                }
                answered.notify_all();
            });
        }
        let is_open = |state: &mut State| new.iter().any(|path| state.asking.contains_key(path));
        let waited = self.answered.wait_timeout_while(state, ANSWERS, is_open);
        let (mut state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        for path in &new {
            if let Some(is_late) = state.asking.get_mut(path) {
                *is_late = true;
            }
        }
    }

    /// What changed and has settled since the last call.
    pub fn poll(&self) -> Changes {
        let mut state = lock(&self.state);
        let now = Instant::now();
        let is_due = |_: &PathBuf, due: &mut Instant| *due <= now;
        let folders: Vec<PathBuf> = state.changed.extract_if(is_due).map(|it| it.0).collect();
        if folders.is_empty() {
            return Changes::default();
        }
        state.told.retain(|_, told| now - *told < SETTLE);
        state
            .told
            .extend(folders.iter().map(|it| (it.clone(), now)));
        Changes {
            folders,
            files: std::mem::take(&mut state.files),
        }
    }

    /// Whether nothing has changed that was not told yet.
    pub fn is_quiet(&self) -> bool {
        let unread = |inotify: &Arc<OwnedFd>| ioctl_fionread(inotify).unwrap_or(0);
        self.inotify.as_ref().map_or(0, unread) == 0 && lock(&self.state).changed.is_empty()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        lock(&self.state).ended = true;
        // Removing a watch sends an event, which has the thread look up and end.
        if let Some(inotify) = &self.inotify {
            let number = lock(&self.state).numbers.values().next().copied();
            let number =
                number.or_else(|| inotify::add_watch(&**inotify, "/", WatchFlags::ATTRIB).ok());
            if let Some(number) = number {
                let _ = inotify::remove_watch(&**inotify, number);
            }
        }
    }
}

/// Reads events as they come, until the watch is dropped.
fn follow(inotify: &OwnedFd, state: &Mutex<State>, wake: &Wake) {
    let mut buffer = [MaybeUninit::<u8>::uninit(); 16 << 10];
    let mut woken = Instant::now();
    loop {
        // What was due when somebody was woken last is theirs to ask for.
        let due = lock(state).due_after(woken);
        let now = Instant::now();
        let left = due.map(|due| due.saturating_duration_since(now));
        if left.is_some_and(|left| left.is_zero()) {
            woken = now;
            wake.wake();
            continue;
        }
        let left = left.and_then(|left| Timespec::try_from(left).ok());
        let mut ready = [PollFd::new(inotify, PollFlags::IN)];
        match poll(&mut ready, left.as_ref()) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => {}
            Err(_) => return,
        }
        let mut reader = inotify::Reader::new(inotify, &mut buffer);
        loop {
            match reader.next() {
                Ok(event) => {
                    let mut state = lock(state);
                    if state.ended {
                        return;
                    }
                    let name = event
                        .file_name()
                        .map(|name| OsStr::from_bytes(name.to_bytes()));
                    state.note(event.wd(), event.events(), name);
                }
                Err(error) => {
                    if io::Error::from(error).kind() != io::ErrorKind::WouldBlock {
                        return;
                    }
                    break;
                }
            }
        }
    }
}

impl State {
    /// The disk of `path` has answered with the number of its watch. True when it may have changed
    /// meanwhile.
    fn answer(&mut self, inotify: &OwnedFd, path: PathBuf, number: Option<i32>) -> bool {
        let is_late = self.asking.remove(&path).unwrap_or(false);
        let is_early = number.is_some_and(|number| self.early.remove(&number));
        if self.asking.is_empty() {
            self.early.clear();
        }
        let Some(number) = number else { return false };
        if self.ended || !self.wanted.contains(&path) {
            let _ = inotify::remove_watch(inotify, number);
            return false;
        }
        self.numbers.insert(path.clone(), number);
        self.folders.insert(number, path.clone());
        if is_late || is_early {
            self.changed.entry(path).or_insert_with(Instant::now);
        }
        is_late || is_early
    }

    /// When something is to be told next, after `then`.
    fn due_after(&self, then: Instant) -> Option<Instant> {
        let dues = self.changed.values().copied();
        dues.filter(|due| *due > then).min()
    }

    /// Marks `folder` as changed. More changes do not put off when that is told, or a file that is
    /// written all the time would never be heard of.
    fn mark(&mut self, folder: PathBuf) {
        let soon = Instant::now() + FIRST;
        let again = self.told.get(&folder).map(|told| *told + SETTLE);
        let due = again.map_or(soon, |again| again.max(soon));
        self.changed.entry(folder).or_insert(due);
    }

    /// Takes in one event.
    fn note(&mut self, number: i32, events: ReadFlags, name: Option<&OsStr>) {
        if events.contains(ReadFlags::QUEUE_OVERFLOW) {
            // Events were dropped, and nobody knows of which folders.
            let all: Vec<PathBuf> = self.folders.values().cloned().collect();
            for folder in all {
                self.mark(folder);
            }
            return;
        }
        if events.contains(ReadFlags::IGNORED) {
            return;
        }
        let Some(folder) = self.folders.get(&number).cloned() else {
            if !self.asking.is_empty() {
                self.early.insert(number);
            }
            return;
        };
        if let Some(name) = name.filter(|_| self.files.len() < MOST_FILES) {
            let file = folder.join(name);
            if self.files.last() != Some(&file) {
                self.files.push(file);
            }
        }
        self.mark(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use maia_testkit::{SilentDisk, TempFolder};

    fn wait(watch: &Watch) -> Changes {
        let begun = Instant::now();
        loop {
            let changes = watch.poll();
            if !changes.folders.is_empty() || begun.elapsed() > Duration::from_secs(3) {
                return changes;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_burst_is_one_change_and_an_unwatched_folder_none() {
        let root = std::env::temp_dir().join(format!("maia-watch-{}", std::process::id()));
        for name in ["a", "b"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&woken);
        let watch = Watch::new(Wake::new(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        watch.set(&HashSet::from([root.join("a"), root.join("b")]));
        watch.set(&HashSet::from([root.join("a")]));
        for n in 0..20 {
            fs::write(root.join(format!("a/{n}")), "x").unwrap();
        }
        fs::write(root.join("b/x"), "x").unwrap();
        let changes = wait(&watch);
        assert_eq!(changes.folders, [root.join("a")]);
        assert!(changes.files.contains(&root.join("a/7")));
        std::thread::sleep(SETTLE);
        assert!(woken.load(std::sync::atomic::Ordering::SeqCst) >= 1);
        assert_eq!(watch.poll(), Changes::default());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_first_change_is_told_at_once_and_those_after_it_together() {
        let folder = TempFolder::new();
        let watch = Watch::new(Wake::none());
        watch.set(&HashSet::from([folder.path().to_owned()]));
        let change = |name: &str| {
            let begun = Instant::now();
            fs::write(folder.path().join(name), "x").unwrap();
            begun
        };
        let begun = change("a");
        assert_eq!(wait(&watch).folders, [folder.path()]);
        assert!(begun.elapsed() < SETTLE / 2, "{:?}", begun.elapsed());
        let begun = change("b");
        change("c");
        let files = wait(&watch).files;
        assert!(begun.elapsed() > SETTLE / 2, "{:?}", begun.elapsed());
        let names: Vec<_> = files.iter().filter_map(|file| file.file_name()).collect();
        assert_eq!(names, ["b", "c"]);
    }

    #[test]
    fn a_disk_that_does_not_answer_keeps_nobody_waiting() {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        for name in ["dead", "here"] {
            fs::create_dir(at(name)).unwrap();
        }
        let Some(disk) = SilentDisk::mount(&at("dead")) else {
            return;
        };
        let watch = Watch::new(Wake::none());
        disk.is_not_waited_for("watching", || {
            watch.set(&HashSet::from([at("dead"), at("here")]));
            fs::write(at("here/new"), "x").unwrap();
            assert_eq!(wait(&watch).folders, [at("here")]);
        });
        drop(disk);
        assert_eq!(watch.poll(), Changes::default());
    }

    #[test]
    fn what_happened_before_the_disk_answered_is_not_missed() {
        let folder = TempFolder::new();
        let path = folder.path().to_owned();
        let inotify = inotify::init(CreateFlags::CLOEXEC).unwrap();
        let mut state = State {
            wanted: HashSet::from([path.clone()]),
            asking: HashMap::from([(path.clone(), false)]),
            ..State::default()
        };
        state.note(1, ReadFlags::CREATE, None);
        assert!(state.answer(&inotify, path.clone(), Some(1)));
        assert!(state.changed.contains_key(&path) && state.early.is_empty());
        state.asking.insert(path.clone(), true);
        state.changed.clear();
        assert!(state.answer(&inotify, path.clone(), Some(1)), "late");
        state.asking.insert(path.clone(), false);
        assert!(!state.answer(&inotify, path, Some(1)));
    }

    #[test]
    fn dropped_events_mean_every_folder() {
        let folders = HashMap::from([(1, "/a".into()), (2, "/b".into())]);
        let mut state = State {
            folders,
            ..State::default()
        };
        state.note(1, ReadFlags::IGNORED, None);
        state.note(9, ReadFlags::CREATE, None);
        assert_eq!(state.changed.len(), 0);
        state.note(-1, ReadFlags::QUEUE_OVERFLOW, None);
        assert_eq!(state.changed.len(), 2);
    }
}
