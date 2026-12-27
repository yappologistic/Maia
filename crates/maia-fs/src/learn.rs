//! What a listing leaves out because asking every file costs several times a listing: tags, where a
//! download came from. Rows ask as they are drawn and get what is known; a worker reads the rest,
//! and the rows are drawn again.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use maia_base::Wake;
use maia_base::work::{Pool, lock};

/// Files known to have something. Past this many all is forgotten and read again as it is asked.
const MOST: usize = 100_000;
/// Files known to have nothing, eight bytes each.
const MOST_BARE: usize = 2_000_000;
/// Files read before the rows are drawn again.
const TOGETHER: usize = 2_000;

/// What was learned of files, by their paths.
#[derive(Debug)]
pub struct Learned<T> {
    shared: Arc<Shared<T>>,
    pool: Pool,
}

#[derive(Debug)]
struct Shared<T> {
    read: fn(&Path) -> Option<T>,
    known: RwLock<Known<T>>,
    asked: Mutex<Asked>,
    /// Counts the times anything was learned, for views that depend on it.
    generation: AtomicU64,
    wake: Wake,
}

#[derive(Debug)]
struct Known<T> {
    with: HashMap<u64, (PathBuf, Arc<T>)>,
    /// Paths by their hash alone: big folders are mostly these.
    without: HashSet<u64>,
    /// Files that changed since they were read, or while they are.
    old: HashSet<u64>,
}

#[derive(Debug, Default)]
struct Asked {
    paths: Vec<PathBuf>,
    /// Asked for and not answered yet.
    open: HashSet<u64>,
    working: bool,
}

/// A path's number: the same for as long as the program runs, on every thread.
fn number(path: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.as_os_str().hash(&mut hasher);
    hasher.finish()
}

impl<T: Send + Sync + 'static> Learned<T> {
    /// Learns with `read`, which gives `None` for a file that has nothing.
    pub fn new(name: &'static str, read: fn(&Path) -> Option<T>, wake: Wake) -> Self {
        let shared = Shared {
            read,
            known: RwLock::new(Known::nothing()),
            asked: Mutex::default(),
            generation: AtomicU64::new(0),
            wake,
        };
        Self {
            shared: Arc::new(shared),
            pool: Pool::new(name, 1),
        }
    }

    /// What is known of `path`: `None` while it is not read yet, which is then on its way;
    /// `Some(None)` when it has nothing. Of a file that changed it is what was known before,
    /// until it is read again.
    pub fn ask(&self, path: &Path) -> Option<Option<Arc<T>>> {
        let (known, number) = (self.peek(path), number(path));
        if known.is_none() || self.shared.known().old.contains(&number) {
            let mut asked = lock(&self.shared.asked);
            if asked.open.insert(number) {
                asked.paths.push(path.to_path_buf());
            }
            if !asked.working {
                asked.working = true;
                let shared = Arc::clone(&self.shared);
                self.pool.run(move || shared.answer());
            }
        }
        known
    }

    /// What is known of `path`, without having it read.
    pub fn peek(&self, path: &Path) -> Option<Option<Arc<T>>> {
        let (known, number) = (self.shared.known(), number(path));
        match known.with.get(&number) {
            Some((of, what)) if of == path => Some(Some(Arc::clone(what))),
            _ => known.without.contains(&number).then_some(None),
        }
    }

    /// `path` was read elsewhere, or written.
    pub fn learn(&self, path: &Path, what: Option<T>) {
        let number = number(path);
        let is_read = lock(&self.shared.asked).open.contains(&number);
        self.shared.land(vec![(path.to_path_buf(), what)]);
        if is_read {
            // What is read of it now may be from before this, and takes its place.
            self.shared.change().old.insert(number);
        }
        self.shared.tell();
    }

    /// `path` changed on the disk: it is read again when next asked for.
    pub fn forget(&self, path: &Path) {
        let number = number(path);
        let is_read = lock(&self.shared.asked).open.contains(&number);
        let mut known = self.shared.change();
        if is_read || known.with.contains_key(&number) || known.without.contains(&number) {
            known.old.insert(number);
            drop(known);
            self.shared.tell();
        }
    }

    /// Changes whenever anything was learned or forgotten.
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Relaxed)
    }

    /// Whether files asked for are still being read.
    pub fn is_busy(&self) -> bool {
        lock(&self.shared.asked).working
    }

    /// Calls `each` with everything known that has not changed since: a file may be gone.
    pub fn each(&self, mut each: impl FnMut(&Path, &T)) {
        let known = self.shared.known();
        for (number, (path, what)) in &known.with {
            if !known.old.contains(number) {
                each(path, what);
            }
        }
    }
}

impl<T> Known<T> {
    fn nothing() -> Self {
        Self {
            with: HashMap::new(),
            without: HashSet::new(),
            old: HashSet::new(),
        }
    }
}

impl<T> Shared<T> {
    fn known(&self) -> RwLockReadGuard<'_, Known<T>> {
        self.known.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self) -> RwLockWriteGuard<'_, Known<T>> {
        self.known.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads what was asked for until nothing is left.
    fn answer(&self) {
        loop {
            let paths = {
                let mut asked = lock(&self.asked);
                if asked.paths.is_empty() {
                    asked.working = false;
                    return;
                }
                // The newest first: they are what is on screen now.
                let keep = asked.paths.len().saturating_sub(TOGETHER);
                asked.paths.split_off(keep)
            };
            // A change from here on may be missed by the reading, and has it read once more.
            let mut known = self.change();
            for path in &paths {
                known.old.remove(&number(path));
            }
            drop(known);
            let read = |path: PathBuf| {
                let what = (self.read)(&path);
                (path, what)
            };
            self.answered(paths.into_iter().map(read).collect());
            self.wake.wake();
        }
    }

    /// Takes in what was read of files that were asked for.
    fn answered(&self, learned: Vec<(PathBuf, Option<T>)>) {
        let numbers: Vec<u64> = learned.iter().map(|(path, _)| number(path)).collect();
        self.land(learned);
        let mut asked = lock(&self.asked);
        for number in &numbers {
            asked.open.remove(number);
        }
        drop(asked);
        // Last: who looks again on this and is told of an old one has to be able to ask for it.
        self.tell();
    }

    /// Has the views that lean on what is known look again.
    fn tell(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    fn land(&self, learned: Vec<(PathBuf, Option<T>)>) {
        let mut known = self.change();
        if known.with.len() >= MOST || known.without.len() >= MOST_BARE {
            known.with.clear();
            known.without.clear();
            // Of those being read it still counts that they changed.
            let asked = lock(&self.asked);
            known.old.retain(|number| asked.open.contains(number));
        }
        for (path, what) in learned {
            let number = number(&path);
            if let Some(what) = what {
                known.without.remove(&number);
                known.with.insert(number, (path, Arc::new(what)));
            } else {
                known.with.remove(&number);
                known.without.insert(number);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn length(path: &Path) -> Option<usize> {
        Some(path.as_os_str().len()).filter(|length| length % 2 == 0)
    }

    fn wait(learned: &Learned<usize>, path: &str) -> Option<usize> {
        let begun = Instant::now();
        loop {
            if let Some(what) = learned.ask(Path::new(path)) {
                return what.as_deref().copied();
            }
            assert!(begun.elapsed() < Duration::from_secs(5), "never read");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Waits until `path` was read once more and gave `what`.
    fn read_again(learned: &Learned<usize>, path: &str, what: Option<usize>) {
        let begun = Instant::now();
        while wait(learned, path) != what {
            assert!(begun.elapsed() < Duration::from_secs(5), "never read again");
        }
    }

    #[test]
    fn it_answers_once_read_and_again_after_a_change() {
        let learned = Learned::new("test", length, Wake::none());
        assert!(learned.ask(Path::new("/abc")).is_none());
        assert_eq!(
            (wait(&learned, "/abc"), wait(&learned, "/ab")),
            (Some(4), None)
        );
        let before = learned.generation();
        learned.learn(Path::new("/ab"), Some(9));
        assert_eq!(wait(&learned, "/ab"), Some(9));
        assert!(learned.generation() > before);
        learned.forget(Path::new("/ab"));
        read_again(&learned, "/ab", None);
    }

    #[test]
    fn what_was_known_of_a_changed_file_stands_until_it_is_read_again() {
        let learned = Learned::new("test", length, Wake::none());
        let path = Path::new("/ab");
        learned.learn(path, Some(9));
        // The one thread that reads is kept busy.
        let (gate, opens) = std::sync::mpsc::channel::<()>();
        learned.pool.run(move || _ = opens.recv());
        let before = learned.generation();
        learned.forget(path);
        assert!(learned.generation() > before, "views ask again");
        assert_eq!(learned.ask(path), Some(Some(Arc::new(9))));
        assert!(learned.is_busy());
        drop(gate);
    }

    #[test]
    fn a_change_while_a_file_is_read_has_it_read_once_more() {
        let learned = Learned::new("test", length, Wake::none());
        let path = Path::new("/abc");
        lock(&learned.shared.asked).open.insert(number(path));
        learned.forget(path);
        // What was read before the change.
        learned.shared.answered(vec![(path.to_path_buf(), Some(9))]);
        assert_eq!(learned.ask(path), Some(Some(Arc::new(9))));
        read_again(&learned, "/abc", Some(4));
    }

    #[test]
    fn what_was_written_while_a_file_is_read_is_not_lost() {
        let learned = Learned::new("test", length, Wake::none());
        let path = Path::new("/abc");
        lock(&learned.shared.asked).open.insert(number(path));
        learned.learn(path, Some(6));
        // What was read before that was written.
        learned.shared.answered(vec![(path.to_path_buf(), Some(9))]);
        read_again(&learned, "/abc", Some(4));
    }

    #[test]
    fn what_changed_while_it_is_read_is_known_to_have_when_all_is_forgotten() {
        let learned = Learned::new("test", length, Wake::none());
        let path = Path::new("/abc");
        lock(&learned.shared.asked).open.insert(number(path));
        learned.forget(path);
        learned.shared.change().without.extend(0..MOST_BARE as u64);
        learned.learn(Path::new("/other"), None);
        assert!(
            learned.shared.known().without.len() < 3,
            "nothing was forgotten"
        );
        learned.shared.answered(vec![(path.to_path_buf(), Some(9))]);
        read_again(&learned, "/abc", Some(4));
    }

    #[test]
    fn who_sees_that_more_is_known_can_ask_for_what_changed() {
        let learned = Learned::new("test", length, Wake::none());
        let path = Path::new("/abc");
        let (is_over, seen) = (AtomicBool::new(false), AtomicU64::new(0));
        let is_read = |round: u64| {
            let begun = Instant::now();
            seen.store(round, Ordering::SeqCst);
            let (shared, path_read) = (Arc::clone(&learned.shared), path.to_path_buf());
            let (done, is_done) = std::sync::mpsc::channel();
            // It changes while the one thread that reads is at it.
            learned.pool.run(move || {
                lock(&shared.asked).open.insert(number(&path_read));
                shared.change().old.insert(number(&path_read));
                shared.tell();
                shared.answered(vec![(path_read, Some(9))]);
                done.send(()).unwrap();
            });
            is_done.recv().unwrap();
            while learned.peek(path) != Some(Some(Arc::new(4))) {
                if begun.elapsed() > Duration::from_secs(3) {
                    return false;
                }
            }
            true
        };
        std::thread::scope(|threads| {
            // As a view does: it asks when more is known, once.
            threads.spawn(|| {
                let mut seen = 0;
                while !is_over.load(Ordering::SeqCst) {
                    let now = learned.generation();
                    if std::mem::replace(&mut seen, now) != now {
                        learned.ask(path);
                    }
                }
            });
            (0..5_000).all(is_read);
            is_over.store(true, Ordering::SeqCst);
        });
        assert_eq!(seen.into_inner(), 4_999, "one was asked for in vain");
    }

    #[test]
    fn many_are_all_read() {
        let learned = Learned::new("test", length, Wake::none());
        for n in 0..3 * TOGETHER {
            learned.ask(Path::new(&format!("/{n}")));
        }
        for n in 0..3 * TOGETHER {
            let path = format!("/{n}");
            assert_eq!(wait(&learned, &path), length(Path::new(&path)));
        }
    }
}
