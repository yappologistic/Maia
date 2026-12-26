//! What a listing leaves out because asking every file costs several times a listing: tags, where a
//! download came from. Rows ask as they are drawn and get what is known; a worker reads the rest,
//! and the rows are drawn again.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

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
        let known = Known {
            with: HashMap::new(),
            without: HashSet::new(),
        };
        let shared = Shared {
            read,
            known: RwLock::new(known),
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
    /// `Some(None)` when it has nothing.
    pub fn ask(&self, path: &Path) -> Option<Option<Arc<T>>> {
        let known = self.peek(path);
        if known.is_none() {
            let mut asked = lock(&self.shared.asked);
            if asked.open.insert(number(path)) {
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
        let number = number(path);
        let known = self
            .shared
            .known
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        match known.with.get(&number) {
            Some((of, what)) if of == path => Some(Some(Arc::clone(what))),
            _ => known.without.contains(&number).then_some(None),
        }
    }

    /// `path` was read elsewhere, or written.
    pub fn learn(&self, path: &Path, what: Option<T>) {
        self.shared.land(vec![(path.to_path_buf(), what)]);
    }

    /// `path` changed on the disk: it is read again when next asked for.
    pub fn forget(&self, path: &Path) {
        let number = number(path);
        let mut known = self
            .shared
            .known
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if known.with.remove(&number).is_some() | known.without.remove(&number) {
            self.shared.generation.fetch_add(1, Ordering::Relaxed);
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

    /// Calls `each` with everything known.
    pub fn each(&self, mut each: impl FnMut(&Path, &T)) {
        let known = self
            .shared
            .known
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        for (path, what) in known.with.values() {
            each(path, what);
        }
    }
}

impl<T> Shared<T> {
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
            self.land(
                paths
                    .into_iter()
                    .map(|path| ((self.read)(&path), path))
                    .map(swap)
                    .collect(),
            );
            self.wake.wake();
        }
    }

    fn land(&self, learned: Vec<(PathBuf, Option<T>)>) {
        let numbers: Vec<u64> = learned.iter().map(|(path, _)| number(path)).collect();
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
        for (&number, (path, what)) in numbers.iter().zip(learned) {
            if let Some(what) = what {
                if known.with.len() >= MOST {
                    known.with.clear();
                }
                known.without.remove(&number);
                known.with.insert(number, (path, Arc::new(what)));
            } else {
                if known.without.len() >= MOST_BARE {
                    known.without.clear();
                }
                known.with.remove(&number);
                known.without.insert(number);
            }
        }
        drop(known);
        self.generation.fetch_add(1, Ordering::Relaxed);
        let mut asked = lock(&self.asked);
        for number in &numbers {
            asked.open.remove(number);
        }
    }
}

fn swap<A, B>((a, b): (A, B)) -> (B, A) {
    (b, a)
}

/// The text of an extended attribute, when the file has one that is short enough to be meant for
/// people. A link's target is asked.
pub(crate) fn attribute(path: &Path, name: &str) -> Option<String> {
    let mut value = [0_u8; 4096];
    let length = rustix::fs::getxattr(path, name, &mut value[..]).ok()?;
    let text = String::from_utf8_lossy(value.get(..length)?);
    let text = text.trim_end_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(wait(&learned, "/ab"), None);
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
