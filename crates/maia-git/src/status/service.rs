//! The statuses of all folders that are shown, read again when something changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::{Cancel, CancelOnDrop, Pool, lock};

use super::{Ignored, Status, read};
use crate::repository::Repository;

/// Folders whose work tree is remembered: more than anyone has open, and a few hundred bytes each.
const MOST_FOLDERS: usize = 4096;
/// Work trees whose status is kept. Each may be megabytes.
const MOST_TREES: usize = 32;
/// Statuses read at the same time. Each git already uses several threads.
const READERS: usize = 3;
/// A build touches files all the time. The next reading waits as long as the last one took, so
/// that marks take half a processor at most, but no longer than this.
const LONGEST_REST: Duration = Duration::from_secs(2);

/// Knows the status of every folder it was shown, and says when there is a new one. Cloning it
/// gives another handle on the same.
#[derive(Clone, Debug)]
pub struct Statuses {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    known: Mutex<Known>,
    pool: Pool,
    tools: Tools,
    wake: Wake,
    ended: CancelOnDrop,
}

#[derive(Debug, Default)]
struct Known {
    ignored: Ignored,
    folders: HashMap<PathBuf, Place>,
    trees: HashMap<Arc<Path>, Tree>,
    /// Counts up, to find what was looked at longest ago.
    clock: u64,
    /// Folders whose work tree is being looked for.
    visits: usize,
}

#[derive(Debug)]
struct Place {
    /// The top of its work tree; `None` for a folder in none.
    root: Option<Arc<Path>>,
    used: u64,
}

#[derive(Debug, Default)]
struct Tree {
    status: Option<Arc<Status>>,
    reading: Reading,
    used: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    No,
    Now,
    /// Something changed since it began.
    AndAgain,
}

impl Statuses {
    /// Nothing is read until a folder is shown.
    pub fn new(tools: &Tools, ignored: Ignored, wake: Wake) -> Self {
        Self {
            shared: Arc::new(Shared {
                known: Mutex::new(Known {
                    ignored,
                    ..Known::default()
                }),
                pool: Pool::new("git status", READERS),
                tools: tools.clone(),
                wake,
                ended: CancelOnDrop(Cancel::new()),
            }),
        }
    }

    /// A folder has come into view: finds its work tree and reads its status anew. What is
    /// known of that tree already is shown until then.
    pub fn visit(&self, folder: &Path) {
        if !self.shared.tools.have("git") {
            return;
        }
        lock(&self.shared.known).visits += 1;
        let (weak, folder) = (Arc::downgrade(&self.shared), folder.to_path_buf());
        self.shared.pool.run_first(move || {
            let Some(shared) = weak.upgrade() else { return };
            let found = Repository::around(&folder, &shared.tools);
            let root: Option<Arc<Path>> = found.as_ref().map(|found| found.root().into());
            let news = {
                let mut known = lock(&shared.known);
                known.remember(folder, root.as_ref())
            };
            if news {
                shared.wake.wake();
            }
            if let Some(root) = root {
                Shared::ask(&shared, &root);
            }
            lock(&shared.known).visits -= 1;
        });
    }

    /// Whether anything is still being looked for or read.
    pub fn is_busy(&self) -> bool {
        let known = lock(&self.shared.known);
        known.visits > 0 || known.trees.values().any(|tree| tree.reading != Reading::No)
    }

    /// Something changed at `path`: the innermost work tree it is in is read again. For what a
    /// watcher sees, and for what Maia changed itself.
    pub fn changed(&self, path: &Path) {
        let root = {
            let known = lock(&self.shared.known);
            // A repository can sit in another's ignored folder.
            let around = known.trees.keys().filter(|root| path.starts_with(root));
            around.max_by_key(|root| root.as_os_str().len()).cloned()
        };
        if let Some(root) = root {
            Shared::ask(&self.shared, &root);
        }
    }

    /// Whether to list what is ignored. A change reads every tree again.
    pub fn list_ignored(&self, ignored: Ignored) {
        let roots: Vec<Arc<Path>> = {
            let mut known = lock(&self.shared.known);
            if std::mem::replace(&mut known.ignored, ignored) == ignored {
                return;
            }
            known.trees.keys().cloned().collect()
        };
        for root in roots {
            Shared::ask(&self.shared, &root);
        }
    }

    /// The status of the work tree around `folder`, as last read. `None` outside of one, and
    /// until the first reading is in.
    pub fn of(&self, folder: &Path) -> Option<Arc<Status>> {
        let mut known = lock(&self.shared.known);
        known.clock += 1;
        let now = known.clock;
        let place = known.folders.get_mut(folder)?;
        place.used = now;
        let root = place.root.clone()?;
        let tree = known.trees.get_mut(&root)?;
        tree.used = now;
        tree.status.clone()
    }

    /// Whether it is known by now if `folder` is in a work tree, and in which.
    pub fn is_known(&self, folder: &Path) -> bool {
        lock(&self.shared.known).folders.contains_key(folder)
    }

    /// The folder to watch for commits and stagings that `folder` should show.
    pub fn git_folder(&self, folder: &Path) -> Option<PathBuf> {
        let status = self.of(folder)?;
        status.repository().git_folder()
    }
}

impl Shared {
    /// Reads a tree, or has it read once more after the reading that is under way.
    fn ask(shared: &Arc<Self>, root: &Arc<Path>) {
        {
            let mut known = lock(&shared.known);
            let Some(tree) = known.trees.get_mut(root) else {
                return;
            };
            if tree.reading != Reading::No {
                tree.reading = Reading::AndAgain;
                return;
            }
            tree.reading = Reading::Now;
        }
        let (weak, root) = (Arc::downgrade(shared), root.clone());
        shared.pool.run(move || {
            while let Some(shared) = weak.upgrade() {
                let begun = Instant::now();
                if !shared.read(&root) {
                    break;
                }
                let rest = begun.elapsed().min(LONGEST_REST);
                drop(shared);
                std::thread::sleep(rest);
            }
        });
    }

    /// Reads the tree once; true when it is to be read again.
    fn read(&self, root: &Arc<Path>) -> bool {
        let ignored = {
            let mut known = lock(&self.known);
            let ignored = known.ignored;
            match known.trees.get_mut(root) {
                Some(tree) => tree.reading = Reading::Now,
                None => return false,
            }
            ignored
        };
        let found = Repository::around(root, &self.tools).filter(|found| found.root() == &**root);
        let status = found.map(|found| read(&found.until(&self.ended.0), ignored));
        let again = {
            let mut known = lock(&self.known);
            let Some(tree) = known.trees.get_mut(root) else {
                return false;
            };
            match status {
                Some(Ok(status)) => tree.status = Some(Arc::new(status)),
                // Most often another git is in the middle of something. What was known is still
                // closer to the truth than nothing.
                Some(Err(_)) => {}
                // It is no repository any more.
                None => tree.status = None,
            }
            let again = tree.reading == Reading::AndAgain;
            tree.reading = if again { Reading::Now } else { Reading::No };
            again
        };
        self.wake.wake();
        again
    }
}

impl Known {
    /// Keeps where a folder belongs; true when that is news.
    fn remember(&mut self, folder: PathBuf, root: Option<&Arc<Path>>) -> bool {
        self.clock += 1;
        if let Some(root) = root {
            if !self.trees.contains_key(root) && self.trees.len() >= MOST_TREES {
                let idle = self.trees.iter().filter(|(_, t)| t.reading == Reading::No);
                let oldest = idle.min_by_key(|(_, t)| t.used).map(|(r, _)| r.clone());
                if let Some(oldest) = oldest {
                    self.trees.remove(&oldest);
                    self.folders
                        .retain(|_, place| place.root.as_ref() != Some(&oldest));
                }
            }
            self.trees.entry(root.clone()).or_default().used = self.clock;
        }
        if self.folders.len() >= MOST_FOLDERS {
            // Those in view are asked for at every frame, so they are never among the oldest.
            let mut used: Vec<u64> = self.folders.values().map(|place| place.used).collect();
            let middle = used.len() / 2;
            let (_, &mut middle, _) = used.select_nth_unstable(middle);
            self.folders.retain(|_, place| place.used > middle);
        }
        let place = Place {
            root: root.cloned(),
            used: self.clock,
        };
        let before = self.folders.insert(folder, place);
        before.is_none_or(|before| before.root.as_ref() != root)
    }
}
