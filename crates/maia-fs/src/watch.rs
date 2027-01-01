//! Folders that are looked at, watched for changes. A burst of changes counts as one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::watch::{Told, Watcher};
use maia_base::work::{Pool, lock, start};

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
    /// By number. Two paths that lead to the same folder may have one.
    folders: HashMap<i32, Vec<PathBuf>>,
    numbers: HashMap<PathBuf, i32>,
    /// Those that are to be watched.
    wanted: HashSet<PathBuf>,
    /// Those whose disks have not answered yet, and whether somebody went on without them.
    asking: HashMap<PathBuf, bool>,
    /// Watches that something happened to before it was known of which folder they are, and
    /// whether they are gone.
    early: HashMap<i32, bool>,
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
    /// None where the system has none to spare: then no change is ever seen.
    watcher: Option<Arc<Watcher>>,
    state: Arc<Mutex<State>>,
    /// Told when a disk has answered.
    answered: Arc<Condvar>,
    asks: Pool,
    wake: Wake,
}

impl Watch {
    /// Watches nothing yet. `wake` is called when there is something to [`Watch::poll`].
    pub fn new(wake: Wake) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let watcher = Watcher::new().ok().map(Arc::new);
        if let Some(watcher) = watcher.clone() {
            let (state, wake) = (Arc::clone(&state), wake.clone());
            start("watch", move || follow(&watcher, &state, &wake));
        }
        Self {
            watcher,
            state,
            answered: Arc::default(),
            asks: Pool::new("watched folders", AT_ONCE),
            wake,
        }
    }

    /// Watches exactly these folders from now on. One on a disk that does not answer is watched
    /// once it does, and counts as changed then.
    pub fn set(&self, wanted: &HashSet<PathBuf>) {
        let Some(watcher) = &self.watcher else { return };
        let mut state = lock(&self.state);
        state.wanted.clone_from(wanted);
        state.leave_unwanted(watcher);
        let is_new = |path: &&PathBuf| state.is_unwatched(path);
        let new: Vec<PathBuf> = wanted.iter().filter(is_new).cloned().collect();
        if new.is_empty() {
            return;
        }
        for path in &new {
            state.asking.insert(path.clone(), false);
            self.ask(watcher, path.clone());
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

    /// Has `path` watched, which is among those asked about.
    fn ask(&self, watcher: &Arc<Watcher>, path: PathBuf) {
        let (watcher, wake) = (Arc::clone(watcher), self.wake.clone());
        let (state, answered) = (Arc::clone(&self.state), Arc::clone(&self.answered));
        self.asks.run(move || {
            let number = watcher.add(&path).ok();
            if lock(&state).answer(&watcher, path, number) {
                wake.wake();
            }
            answered.notify_all();
        });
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
        for path in &folders {
            // It went. When another one is in its place, that is watched from now on, and it
            // counts as changed once it is: whoever is told now may look before that.
            let is_unwatched = state.is_unwatched(path);
            if let Some(watcher) = self.watcher.as_ref().filter(|_| is_unwatched) {
                state.asking.insert(path.clone(), true);
                self.ask(watcher, path.clone());
            }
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
        let is_told = self
            .watcher
            .as_ref()
            .is_none_or(|watcher| watcher.is_quiet());
        is_told && lock(&self.state).changed.is_empty()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        lock(&self.state).ended = true;
        if let Some(watcher) = &self.watcher {
            watcher.end();
        }
    }
}

/// Takes in what the system tells, until the watch is dropped.
fn follow(watcher: &Watcher, state: &Mutex<State>, wake: &Wake) {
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
        let waited = watcher.wait(left, &mut |told| lock(state).note(told));
        if waited.is_err() || lock(state).ended {
            return;
        }
    }
}

impl State {
    /// Whether `path` is to be watched, and neither is nor is asked about.
    fn is_unwatched(&self, path: &Path) -> bool {
        self.wanted.contains(path)
            && !self.numbers.contains_key(path)
            && !self.asking.contains_key(path)
    }

    /// Lets go of what is not to be watched any more.
    fn leave_unwanted(&mut self, watcher: &Watcher) {
        let wanted = &self.wanted;
        let is_left = |path: &PathBuf, _: &mut i32| !wanted.contains(path);
        for (path, number) in self.numbers.extract_if(is_left) {
            let Some(paths) = self.folders.get_mut(&number) else {
                continue;
            };
            paths.retain(|other| *other != path);
            if paths.is_empty() {
                self.folders.remove(&number);
                watcher.remove(number);
            }
        }
    }

    /// The disk of `path` has answered with the number of its watch. True when it may have changed
    /// meanwhile.
    fn answer(&mut self, watcher: &Watcher, path: PathBuf, number: Option<i32>) -> bool {
        let is_late = self.asking.remove(&path).unwrap_or(false);
        let early = number.and_then(|number| self.early.remove(&number));
        if self.asking.is_empty() {
            self.early.clear();
        }
        let Some(number) = number else { return false };
        let is_shared = self.folders.contains_key(&number);
        if self.ended || !self.wanted.contains(&path) {
            if !is_shared {
                watcher.remove(number);
            }
            return false;
        }
        // One that is gone already is asked about once more, when it is told.
        if early != Some(true) {
            self.numbers.insert(path.clone(), number);
            self.folders.entry(number).or_default().push(path.clone());
        }
        let has_changed = is_late || early.is_some();
        if has_changed {
            self.changed.entry(path).or_insert_with(Instant::now);
        }
        has_changed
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

    /// Something is told of a watch that is of no folder known yet.
    fn note_early(&mut self, number: i32, is_gone: bool) {
        if !self.asking.is_empty() {
            *self.early.entry(number).or_default() |= is_gone;
        }
    }

    /// Takes in one thing told.
    fn note(&mut self, told: Told<'_>) {
        let (folders, name) = match told {
            Told::In(number, name) => match self.folders.get(&number) {
                Some(folders) => (folders.clone(), name),
                None => return self.note_early(number, false),
            },
            Told::Gone(number) => {
                let Some(folders) = self.folders.remove(&number) else {
                    return self.note_early(number, true);
                };
                for folder in &folders {
                    self.numbers.remove(folder);
                }
                (folders, None)
            }
            Told::Lost => (self.folders.values().flatten().cloned().collect(), None),
        };
        for folder in folders {
            if let Some(name) = name.filter(|_| self.files.len() < MOST_FILES) {
                let file = folder.join(name);
                if self.files.last() != Some(&file) {
                    self.files.push(file);
                }
            }
            self.mark(folder);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use maia_testkit::TempFolder;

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
        let folder = TempFolder::new();
        let root = folder.path().to_path_buf();
        for name in ["a", "b"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let woken = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&woken);
        let watch = Watch::new(Wake::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        watch.set(&HashSet::from([root.join("a"), root.join("b")]));
        watch.set(&HashSet::from([root.join("a")]));
        let begun = Instant::now();
        for n in 0..20 {
            fs::write(root.join(format!("a/{n}")), "x").unwrap();
        }
        fs::write(root.join("b/x"), "x").unwrap();
        // Whoever takes a change before it was told is not woken for it.
        while woken.load(Ordering::SeqCst) == 0 {
            assert!(begun.elapsed() < Duration::from_secs(3), "nobody was woken");
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut files = HashSet::new();
        while !files.contains(&root.join("a/19")) {
            let changes = wait(&watch);
            assert_eq!(changes.folders, [root.join("a")]);
            files.extend(changes.files);
        }
        assert!(files.contains(&root.join("a/7")));
        // The first is told at once, all that follow it together, as long as it takes.
        let most = 2 + begun.elapsed().as_millis() / SETTLE.as_millis();
        let woken = woken.load(Ordering::SeqCst);
        assert!(woken as u128 <= most, "woken {woken} times, not {most}");
    }

    /// Three files are made, the last two once the first was told. Says how much later that was than
    /// the system told it, and how often the folder was told for the other two.
    fn three_changes() -> (Duration, usize) {
        let folder = TempFolder::new();
        let watch = Watch::new(Wake::none());
        watch.set(&HashSet::from([folder.path().to_owned()]));
        // How long the system takes to tell is its own; this hears it with nothing between.
        let bare = Watcher::new().unwrap();
        bare.add(folder.path()).unwrap();
        let (tell, heard) = std::sync::mpsc::channel();
        start("a bare watcher", move || {
            let longest = Some(Duration::from_secs(3));
            let _ = bare.wait(longest, &mut |_| {
                let _ = tell.send(Instant::now());
            });
        });
        let change = |name: &str| fs::write(folder.path().join(name), "x").unwrap();
        // What is told next, and when that was.
        let next = || {
            let changes = wait(&watch);
            assert_eq!(changes.folders, [folder.path()]);
            (changes.files, lock(&watch.state).told[folder.path()])
        };
        change("a");
        let (_, first) = next();
        change("b");
        change("c");
        let (mut last, mut times, mut later) = (first, 0, Vec::new());
        while !later.contains(&folder.path().join("c")) {
            let (files, told) = next();
            assert!(told - last >= SETTLE, "{:?}", told - last);
            (last, times) = (told, times + 1);
            // To make a file and to write to it are two events, and a system may tell the second
            // one only now. The folder is read once either way.
            later.extend(files.into_iter().filter(|file| !file.ends_with("a")));
        }
        later.dedup();
        assert_eq!(later, ["b", "c"].map(|name| folder.path().join(name)));
        (
            first.saturating_duration_since(heard.recv().unwrap()),
            times,
        )
    }

    #[test]
    fn the_first_change_is_told_at_once_and_those_after_it_together() {
        // A machine that is busy adds to it now and then. What Maia itself adds is there every time.
        let tries: Vec<_> = (0..20).map(|_| three_changes()).collect();
        let is_right = |(late, times): &(Duration, usize)| *late < SETTLE / 2 && *times == 1;
        assert!(tries.iter().any(is_right), "{tries:?}");
    }

    #[test]
    fn a_folder_in_the_place_of_one_that_went_is_watched() {
        let folder = TempFolder::new();
        let path = folder.path().join("it");
        fs::create_dir(&path).unwrap();
        let watch = Watch::new(Wake::none());
        watch.set(&HashSet::from([path.clone()]));
        fs::remove_dir(&path).unwrap();
        fs::create_dir(&path).unwrap();
        // It is told that something happened, and what is there now is looked at.
        while !wait(&watch).folders.is_empty() {}
        fs::write(path.join("new"), "x").unwrap();
        assert_eq!(wait(&watch).folders, [path]);
    }

    #[test]
    fn a_folder_by_two_paths_is_watched_as_long_as_one_is_wanted() {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        fs::create_dir(at("it")).unwrap();
        if !maia_testkit::link(at("it"), &at("link")) {
            return;
        }
        let watch = Watch::new(Wake::none());
        watch.set(&HashSet::from([at("it")]));
        watch.set(&HashSet::from([at("it"), at("link")]));
        fs::write(at("it/a"), "x").unwrap();
        let begun = Instant::now();
        let mut told = HashSet::new();
        while told.len() < 2 && begun.elapsed() < Duration::from_secs(5) {
            told.extend(wait(&watch).folders);
        }
        assert_eq!(told, HashSet::from([at("it"), at("link")]));
        while !wait(&watch).folders.is_empty() {}
        watch.set(&HashSet::from([at("link")]));
        fs::write(at("it/b"), "x").unwrap();
        assert_eq!(wait(&watch).folders, [at("link")]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_disk_that_does_not_answer_keeps_nobody_waiting() {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        for name in ["dead", "here"] {
            fs::create_dir(at(name)).unwrap();
        }
        let Some(disk) = maia_testkit::SilentDisk::mount(&at("dead")) else {
            return;
        };
        let watch = Watch::new(Wake::none());
        disk.is_not_waited_for("watching", || {
            watch.set(&HashSet::from([at("dead"), at("here")]));
            fs::write(at("here/new"), "x").unwrap();
            assert_eq!(wait(&watch).folders, [at("here")]);
        });
        drop(disk);
        // Whoever had asked the disk by then got no answer from it. A question that comes later finds
        // the folder below, which counts as changed. Nothing else did.
        let Changes { folders, files } = wait(&watch);
        assert!(
            folders.iter().all(|path| *path == at("dead")),
            "{folders:?}"
        );
        assert_eq!(files, Vec::<PathBuf>::new());
    }

    #[test]
    fn what_happened_before_the_disk_answered_is_not_missed() {
        let folder = TempFolder::new();
        let path = folder.path().to_owned();
        let watcher = Watcher::new().unwrap();
        let mut state = State {
            wanted: HashSet::from([path.clone()]),
            asking: HashMap::from([(path.clone(), false)]),
            ..State::default()
        };
        state.note(Told::In(1, None));
        assert!(state.answer(&watcher, path.clone(), Some(1)));
        assert!(state.changed.contains_key(&path) && state.early.is_empty());
        state.asking.insert(path.clone(), true);
        state.changed.clear();
        assert!(state.answer(&watcher, path.clone(), Some(1)), "late");
        state.asking.insert(path.clone(), false);
        assert!(!state.answer(&watcher, path.clone(), Some(1)));
        // One that went meanwhile is asked about again.
        state.numbers.clear();
        state.folders.clear();
        state.asking.insert(path.clone(), false);
        state.note(Told::Gone(1));
        state.note(Told::In(1, None));
        assert!(state.answer(&watcher, path.clone(), Some(1)));
        assert!(state.is_unwatched(&path) && state.changed.contains_key(&path));
    }

    #[test]
    fn dropped_events_mean_every_folder() {
        let folders = HashMap::from([(1, vec!["/a".into()]), (2, vec!["/b".into()])]);
        let mut state = State {
            folders,
            ..State::default()
        };
        state.note(Told::In(9, None));
        assert_eq!(state.changed.len(), 0);
        state.note(Told::Lost);
        assert_eq!(state.changed.len(), 2);
    }
}
