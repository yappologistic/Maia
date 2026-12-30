//! Folders that open in the list itself: one, or everything below it.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::{Wake, names};
use maia_fs::gather::Branches;
use maia_fs::listing::{Batch, Builder, Listing};

use super::Tab;

/// Folders that open by themselves in one list. A person looks through some hundred rows; below a
/// home folder there are a hundred thousand folders, and reading them all would take minutes.
pub const MOST_OPEN: usize = 5_000;
/// Open folders to be told about when something in them changes. The system has only so many
/// watches for all programs together.
const MOST_WATCHED: usize = 1_000;

/// Everything below some folders on its way into the list.
#[derive(Default)]
pub struct Deep {
    reading: Option<Reading>,
    /// The place in which everything was opened, so that the next time folds it.
    whole: Option<PathBuf>,
    /// The place in which there was more than [`MOST_OPEN`].
    full: Option<PathBuf>,
    /// Whether it ended and nobody asked yet.
    ended: bool,
}

struct Reading {
    /// The place whose folders are read. Another one in the tab ends it.
    root: PathBuf,
    branches: Branches,
    /// Folders that may still be opened.
    left: usize,
    /// Whether hidden folders open too, as they are listed.
    hidden: bool,
}

impl Reading {
    /// Asks for the folder `below` the root. False when there were too many already; those that
    /// are `open` were counted before.
    fn ask(&mut self, below: PathBuf, open: &HashSet<PathBuf>) -> bool {
        if !open.contains(&self.root.join(&below)) {
            let Some(left) = self.left.checked_sub(1) else {
                return false;
            };
            self.left = left;
        }
        self.branches.read(&self.root, below);
        true
    }
}

impl Deep {
    /// Whether folders are being opened.
    pub fn is_going(&self) -> bool {
        self.reading.is_some()
    }

    /// Whether they were until now. Says so once.
    pub fn has_ended(&mut self) -> bool {
        std::mem::take(&mut self.ended)
    }

    /// Opens no more. True when it was about to.
    pub fn stop(&mut self) -> bool {
        self.ended |= self.reading.is_some();
        self.reading.take().is_some()
    }
}

/// The folders in `batch` that open with the one it is of. Links are left alone: they lead out of
/// it, or round in a circle.
fn folders_in(root: &Path, batch: &Arc<Batch>, hidden: bool) -> Vec<PathBuf> {
    let mut alone = Listing::new(root);
    alone.push(Arc::clone(batch));
    let mut folders = Vec::new();
    alone.each(0..alone.end(), |_, item| {
        if item.is_folder() && !item.is_link() && (hidden || !item.is_hidden()) {
            let path = item.path(root);
            folders.extend(path.strip_prefix(root).map(Path::to_path_buf).ok());
        }
    });
    folders
}

impl Tab {
    /// Opens the folder `path` in the list, or folds it.
    pub fn unfold(&mut self, path: &Path, open: bool) {
        let folders = Arc::make_mut(&mut self.open);
        if open {
            folders.insert(path.to_owned());
            if let Ok(below) = path.strip_prefix(&self.path) {
                self.branches.read(&self.path, below.to_owned());
            }
        } else {
            folders.remove(path);
        }
        self.refresh();
    }

    /// Reads the folders that are open in the list.
    pub(super) fn read_open(&mut self) {
        self.again.branches = true;
        for open in self.open.iter() {
            if let Ok(below) = open.strip_prefix(&self.path) {
                self.branches.read(&self.path, below.to_owned());
            }
        }
    }

    /// Reads them once it is a tree again: in the other views nobody was told what changed in them.
    pub(super) fn open_again(&mut self) {
        let is_tree = self.is_tree();
        let were_followed = std::mem::replace(&mut self.again.branches, is_tree);
        if is_tree && !were_followed {
            self.read_open();
        }
    }

    /// Folds `path` and everything below it.
    pub fn fold_all(&mut self, path: &Path) {
        self.deep.stop();
        self.deep.full = None;
        Arc::make_mut(&mut self.open).retain(|open| !open.starts_with(path));
        self.refresh();
    }

    /// Opens the folder `path` and everything below it, one after the other as they are read. For
    /// the place itself that is everything. `hidden` says whether hidden folders are listed.
    pub fn unfold_all(&mut self, path: &Path, hidden: bool, wake: &Wake) {
        if !self.is_tree() {
            return;
        }
        let whole = path == self.path;
        let below: Vec<PathBuf> = if whole {
            self.deep.whole = Some(path.to_owned());
            let mut folders = Vec::new();
            self.listing.each(0..self.listing.end(), |_, item| {
                let is_top = item.folder().as_os_str().is_empty();
                if is_top && item.is_folder() && !item.is_link() && (hidden || !item.is_hidden()) {
                    folders.push(names::from_bytes(item.name().to_vec()).into());
                }
            });
            folders
        } else {
            let below = path.strip_prefix(&self.path);
            below.map(Path::to_path_buf).into_iter().collect()
        };
        let open = self.open.iter().filter(|open| open.starts_with(&self.path));
        let left = MOST_OPEN.saturating_sub(open.count());
        let reading = self.deep.reading.get_or_insert_with(|| Reading {
            root: self.path.clone(),
            branches: Branches::new(wake.clone()),
            left,
            hidden,
        });
        self.deep.full = None;
        for below in below {
            if !reading.ask(below, &self.open) {
                self.deep.full = Some(self.path.clone());
                break;
            }
        }
        self.end_deep();
    }

    /// Whether everything was opened here and is open still.
    pub fn is_unfolded(&self) -> bool {
        self.is_tree()
            && self.deep.whole.as_ref() == Some(&self.path)
            && self.open.iter().any(|open| open.starts_with(&self.path))
    }

    /// Whether there were more folders than are opened by themselves.
    pub fn is_unfolded_in_part(&self) -> bool {
        self.is_tree() && self.deep.full.as_ref() == Some(&self.path)
    }

    /// The folders to be told about when something in them changes.
    pub fn watched(&self) -> impl Iterator<Item = &PathBuf> {
        let below = self
            .is_tree()
            .then(|| self.open.iter())
            .into_iter()
            .flatten()
            .take(MOST_WATCHED);
        let own = self.is_real().then_some(&self.path);
        own.into_iter()
            .chain(self.archive.as_ref())
            .chain(&self.bins)
            .chain(below)
    }

    /// Nothing more to come ends it.
    fn end_deep(&mut self) {
        let reading = self.deep.reading.as_ref();
        if reading.is_some_and(|reading| reading.branches.waiting() == 0) {
            self.deep.stop();
        }
    }

    /// Takes in the folders of the tree that were read.
    pub(super) fn take_branches(&mut self) {
        if matches!(self.reading, super::Reading::Gather(_)) {
            // What they are in comes first.
            return;
        }
        let mut read = Vec::new();
        while let Some((below, found)) = self.branches.take() {
            read.push((below.clone(), Arc::new(whole_or_empty(&below, found))));
        }
        let stays = self.is_tree();
        if let Some(reading) = &mut self.deep.reading {
            if !stays || reading.root != self.path {
                self.deep.stop();
            } else {
                let mut opened = Vec::new();
                while let Some((below, found)) = reading.branches.take() {
                    let batch = Arc::new(whole_or_empty(&below, found));
                    for folder in folders_in(&reading.root, &batch, reading.hidden) {
                        if !reading.ask(folder, &self.open) {
                            self.deep.full = Some(reading.root.clone());
                            break;
                        }
                    }
                    opened.push(reading.root.join(&below));
                    read.push((below, batch));
                }
                if !opened.is_empty() {
                    Arc::make_mut(&mut self.open).extend(opened);
                }
                self.end_deep();
            }
        }
        if read.is_empty() {
            return;
        }
        let now = self.moment();
        let mut moved = false;
        let mut listing = self.newest().clone();
        for (below, batch) in read {
            self.reads += 1;
            // Numbers of items change when a folder was known already.
            moved |= listing.replace(&below, batch);
        }
        if self.is_coming() || moved && self.comes_later(&listing) {
            return self.bring(listing, now);
        }
        self.heed_letting_go();
        self.listing = listing;
        if moved {
            self.choose_again(&now);
        } else if let Some(restore) = self.restore.take() {
            self.choose_again(&restore);
        }
        self.choose_awaited();
        self.stale = true;
    }
}

/// One that cannot be read shows as empty.
fn whole_or_empty(below: &Path, read: io::Result<Batch>) -> Batch {
    read.unwrap_or_else(|_| {
        // Of this folder alone: one that is of the place too would say that nothing is in that.
        let mut nothing = Builder::default();
        nothing.folder(below, false);
        nothing.finish()
    })
}
