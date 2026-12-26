//! How much is in a folder, all the way down: bytes, files and folders. Worked out off the frame,
//! for the folders that are looked at.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use maia_base::Wake;
use maia_base::folder::{Id, Kind};
use maia_base::work::{Cancel, Pool, lock};

use crate::walk::{Folder, Options, on_virtual, walk};

/// Folders whose totals are kept; past it all are forgotten and worked out again as asked.
const MOST: usize = 200_000;

/// What is in a folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    /// Lengths of the files added up, a file with several names once.
    pub size: u64,
    /// Files at any depth.
    pub files: u64,
    /// Folders at any depth.
    pub folders: u64,
}

impl std::ops::AddAssign for Total {
    fn add_assign(&mut self, other: Self) {
        self.size += other.size;
        self.files += other.files;
        self.folders += other.folders;
    }
}

/// Files with several names met so far.
type Seen = Mutex<HashSet<Id>>;

/// Adds up a folder, and each folder directly in it on the way: that is where one goes next.
/// Other disks mounted below are not counted.
pub fn count(root: &Path, threads: usize, cancel: &Cancel) -> (Total, Vec<(PathBuf, Total)>) {
    if on_virtual(root) {
        return (Total::default(), Vec::new());
    }
    let seen = Seen::default();
    let children: Mutex<Vec<PathBuf>> = Mutex::default();
    let options = Options {
        hidden: true,
        other_disks: false,
        threads,
    };
    // Each thread adds up by child; what is passed down is the child's number, 0 for the root.
    let parts = walk(
        root,
        &options,
        cancel,
        0,
        |folder, &child: &usize, sums: &mut Vec<Total>| {
            let child = if folder.depth == 1 {
                let mut children = lock(&children);
                children.push(folder.path.to_path_buf());
                children.len()
            } else {
                child
            };
            if sums.len() <= child {
                sums.resize(child + 1, Total::default());
            }
            if let Some(sum) = sums.get_mut(child) {
                *sum += own(folder, &seen);
            }
            child
        },
    );
    let mut sums = Vec::new();
    for part in parts.unwrap_or_default() {
        if part.len() > sums.len() {
            sums.resize(part.len(), Total::default());
        }
        for (sum, part) in sums.iter_mut().zip(part) {
            *sum += part;
        }
    }
    let mut total = Total::default();
    for sum in &sums {
        total += *sum;
    }
    let children = children
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    (
        total,
        children.into_iter().zip(sums.into_iter().skip(1)).collect(),
    )
}

/// What is directly in one folder.
fn own(folder: &Folder<'_>, seen: &Seen) -> Total {
    let mut sum = Total::default();
    for index in 0..folder.names.len() {
        if folder.names.what(index) == Kind::Folder {
            sum.folders += 1;
            continue;
        }
        let Ok(about) = folder.names.look(folder.open, index) else {
            continue;
        };
        sum.files += 1;
        if about.links == 1 || lock(seen).insert(about.id) {
            sum.size += about.size;
        }
    }
    sum
}

/// The totals of folders, as far as they were worked out.
#[derive(Debug)]
pub struct Totals {
    shared: Arc<Shared>,
    pool: Pool,
    waiting: HashSet<PathBuf>,
}

#[derive(Debug)]
struct Shared {
    /// With whether it still holds: one that changed is shown until the new one is there.
    known: RwLock<HashMap<PathBuf, (Total, bool)>>,
    done: Mutex<Vec<PathBuf>>,
    /// Asked for by those who only read, and not begun yet.
    asked: Mutex<HashSet<PathBuf>>,
    /// Counts the times a total came or was forgotten.
    generation: AtomicU64,
    /// Given to the work under way; a new one takes its place when that is called off.
    cancel: Mutex<Cancel>,
    wake: Wake,
}

impl Shared {
    fn get(&self, path: &Path) -> Option<(Total, bool)> {
        self.known
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(path)
            .copied()
    }
}

/// What can be asked of [`Totals`] from any thread.
#[derive(Clone, Debug)]
pub struct Known(Arc<Shared>);

impl Known {
    /// The total of the folder at `path`, once worked out.
    pub fn get(&self, path: &Path) -> Option<Total> {
        self.0.get(path).map(|(total, _)| total)
    }

    /// The same, unless something in there has changed since.
    pub fn holding(&self, path: &Path) -> Option<Total> {
        let known = self.0.get(path).filter(|(_, holds)| *holds);
        known.map(|(total, _)| total)
    }

    /// The same as [`get`](Self::get). One that is not known is worked out from the next [`Totals::poll`] on.
    pub fn ask(&self, path: &Path) -> Option<Total> {
        let known = self.0.get(path);
        if !known.is_some_and(|(_, holds)| holds) {
            let mut asked = lock(&self.0.asked);
            let is_first = asked.is_empty();
            asked.insert(path.to_path_buf());
            drop(asked);
            if is_first {
                self.0.wake.wake();
            }
        }
        known.map(|(total, _)| total)
    }

    /// Changes whenever a total came or was forgotten.
    pub fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::Relaxed)
    }
}

/// A folder that is added up. It is done with when this goes, whatever happens on the way.
struct Work {
    shared: Arc<Shared>,
    path: PathBuf,
    cancel: Cancel,
}

impl Drop for Work {
    fn drop(&mut self) {
        // Nobody waits for what was called off, or for newer work.
        if self.cancel.is_cancelled() {
            return;
        }
        lock(&self.shared.done).push(std::mem::take(&mut self.path));
        self.shared.generation.fetch_add(1, Ordering::Relaxed);
        self.shared.wake.wake();
    }
}

impl Totals {
    /// None yet.
    pub fn new(wake: Wake) -> Self {
        let shared = Shared {
            known: RwLock::default(),
            done: Mutex::default(),
            asked: Mutex::default(),
            generation: AtomicU64::new(0),
            cancel: Mutex::default(),
            wake,
        };
        // Two at a time, so that one huge folder does not hold up the small ones.
        Self {
            shared: Arc::new(shared),
            pool: Pool::new("sizes", 2),
            waiting: HashSet::new(),
        }
    }

    /// To ask with, from any thread.
    pub fn known(&self) -> Known {
        Known(Arc::clone(&self.shared))
    }

    /// The total of the folder at `path`, once worked out.
    pub fn get(&self, path: &Path) -> Option<Total> {
        self.shared.get(path).map(|(total, _)| total)
    }

    /// Has the total of `path` worked out, unless it is known or under way.
    pub fn want(&mut self, path: &Path) {
        let known = self.shared.get(path).is_some_and(|(_, holds)| holds);
        if known || !self.waiting.insert(path.to_path_buf()) {
            return;
        }
        let work = Work {
            shared: Arc::clone(&self.shared),
            path: path.to_path_buf(),
            cancel: lock(&self.shared.cancel).clone(),
        };
        self.pool.run(move || {
            let Work {
                shared,
                path,
                cancel,
            } = &work;
            if cancel.is_cancelled() {
                return;
            }
            let (total, children) = count(path, 3, cancel);
            if cancel.is_cancelled() {
                return;
            }
            let mut known = shared.known.write().unwrap_or_else(PoisonError::into_inner);
            if known.len() + children.len() > MOST {
                known.clear();
            }
            known.extend(
                children
                    .into_iter()
                    .map(|(path, total)| (path, (total, true))),
            );
            known.insert(path.clone(), (total, true));
        });
    }

    /// Begins what was asked for. Whether totals came since the last call.
    pub fn poll(&mut self) -> bool {
        let asked = std::mem::take(&mut *lock(&self.shared.asked));
        for path in &asked {
            self.want(path);
        }
        let done = std::mem::take(&mut *lock(&self.shared.done));
        for path in &done {
            self.waiting.remove(path);
        }
        !done.is_empty()
    }

    /// Whether nothing is being worked out.
    pub fn is_idle(&self) -> bool {
        self.waiting.is_empty() && lock(&self.shared.asked).is_empty()
    }

    /// Drops what is waiting or under way: the folder it was for is no longer shown.
    pub fn stop(&mut self) {
        let mut cancel = lock(&self.shared.cancel);
        cancel.cancel();
        *cancel = Cancel::new();
        drop(cancel);
        self.pool.clear();
        self.waiting.clear();
    }

    /// Something in `path` changed: its total and those of the folders above it
    /// are worked out again when they are next asked for.
    pub fn forget(&mut self, path: &Path) {
        let mut known = self
            .shared
            .known
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for path in path.ancestors() {
            if let Some((_, holds)) = known.get_mut(path) {
                *holds = false;
            }
        }
        self.shared.generation.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn everything_counts_once() {
        let folder = maia_testkit::TempFolder::new();
        let root = folder.path().to_path_buf();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/x"), vec![0; 100]).unwrap();
        fs::write(root.join("y"), vec![0; 10]).unwrap();
        fs::hard_link(root.join("y"), root.join("a/again")).unwrap();
        let round = root.join("a/b/round");
        let is_linked = maia_testkit::link(&root, &round);
        let link = fs::symlink_metadata(&round).map_or(0, |about| about.len());
        let (total, children) = count(&root, 1, &Cancel::new());
        assert_eq!(
            total,
            Total {
                size: 110 + link,
                files: 3 + u64::from(is_linked),
                folders: 2
            }
        );
        assert_eq!(children.len(), 1);
        assert_eq!(
            (children[0].0.as_path(), children[0].1.files),
            (&*root.join("a"), 2 + u64::from(is_linked))
        );

        let mut totals = Totals::new(Wake::none());
        totals.want(&root);
        while !totals.poll() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(totals.is_idle());
        assert_eq!(
            (totals.get(&root), totals.get(&root.join("a")).is_some()),
            (Some(total), true)
        );
        // What changed is still shown, until someone asks and the new sum is there.
        fs::write(root.join("a/b/more"), vec![0; 7]).unwrap();
        let before = totals.known().generation();
        totals.forget(&root.join("a/b"));
        assert_ne!(totals.known().generation(), before);
        assert_eq!(totals.known().ask(&root), Some(total));
        while !totals.poll() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(totals.get(&root).unwrap().size, total.size + 7);
    }
}
