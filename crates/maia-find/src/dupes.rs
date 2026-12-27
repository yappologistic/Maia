//! Files with the same contents, whatever their names.
//!
//! Sizes rule out most files without reading them; files of one size are compared by their two
//! ends, then whole. In each set the oldest copy is the one to keep. Before any other is given
//! up, [`check`] compares it byte for byte with one that stays.

pub(crate) mod find;
mod hash;

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use maia_base::work::{Cancel, CancelOnDrop, lock, start};
use maia_base::{Wake, say};

use crate::parallel;
use find::News;

/// One of several files with the same contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// The file.
    pub path: PathBuf,
    /// When it was last written, in seconds since 1970.
    pub modified: i64,
    /// Giving it up frees nothing: it has another name elsewhere, or shares its place on the disk
    /// with a copy before it.
    pub takes_none: bool,
}

/// Files with the same contents; the first is the one to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    /// Bytes in each.
    pub size: u64,
    /// The copies, at least two.
    pub files: Vec<Copy>,
}

impl Set {
    /// The copy to keep.
    pub fn first(&self) -> Option<&Path> {
        self.files.first().map(|copy| &*copy.path)
    }

    /// Bytes that giving up every copy but the first frees.
    pub fn spare(&self) -> u64 {
        let more = self.files.iter().skip(1).filter(|copy| !copy.takes_none);
        self.size * more.count() as u64
    }
}

/// How far a search is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Files met.
    pub counted: usize,
    /// Files compared, of those that share their size with another.
    pub compared: usize,
    /// How many of those there are, once known.
    pub to_compare: usize,
}

#[derive(Debug, Default)]
struct Counts {
    counted: AtomicUsize,
    compared: AtomicUsize,
    to_compare: AtomicUsize,
}

#[derive(Debug)]
struct Scan {
    sets: Receiver<Set>,
    counts: Arc<Counts>,
    _stop: CancelOnDrop,
}

/// The duplicates below a folder, as they are found, and which of them are checked. Dropping it
/// stops the search.
#[derive(Debug)]
pub struct Duplicates {
    /// The sets, those that free the most first once the search is through.
    pub sets: Vec<Set>,
    /// The copies to give up.
    pub checked: HashSet<PathBuf>,
    scan: Option<Scan>,
    progress: Progress,
}

impl Duplicates {
    /// Looks below `root`. Hidden files, build output and installed packages, links and other
    /// file systems are not looked at.
    pub fn start(root: PathBuf, wake: Wake) -> Self {
        let (tx, sets) = channel();
        let counts = Arc::new(Counts::default());
        let (cancel, theirs) = (Cancel::new(), Arc::clone(&counts));
        let stop = CancelOnDrop(cancel.clone());
        start("duplicates", move || {
            let tx = Mutex::new(tx);
            find::find(&root, &cancel, &|news| {
                // Counts change by the thousand; one step in a few hundred is news.
                let new = match news {
                    News::Counted(files) => {
                        theirs.counted.fetch_max(files, Relaxed) >> 9 < files >> 9
                    }
                    News::Compared(files, of) => {
                        theirs.to_compare.store(of, Relaxed);
                        theirs.compared.fetch_max(files, Relaxed) >> 8 < files >> 8 || files == of
                    }
                    News::Set(set) => lock(&tx).send(set).is_ok(),
                };
                if new {
                    wake.wake();
                }
            });
            drop(tx);
            wake.wake();
        });
        Self {
            sets: Vec::new(),
            checked: HashSet::new(),
            scan: Some(Scan {
                sets,
                counts,
                _stop: stop,
            }),
            progress: Progress::default(),
        }
    }

    /// Takes in what was found. True when the sets changed.
    pub fn poll(&mut self) -> bool {
        let Some(scan) = &self.scan else {
            return false;
        };
        self.progress = Progress {
            counted: scan.counts.counted.load(Relaxed),
            compared: scan.counts.compared.load(Relaxed),
            to_compare: scan.counts.to_compare.load(Relaxed),
        };
        let before = self.sets.len();
        loop {
            match scan.sets.try_recv() {
                Ok(set) => self.sets.push(set),
                Err(TryRecvError::Empty) => return self.sets.len() > before,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        self.scan = None;
        self.sets.sort_by(|a, b| {
            let freed = b.spare().cmp(&a.spare());
            freed.then_with(|| a.first().cmp(&b.first()))
        });
        true
    }

    /// Whether everything was compared.
    pub fn done(&self) -> bool {
        self.scan.is_none()
    }

    /// How far the search is.
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Checks a copy, or takes the check off.
    pub fn toggle(&mut self, path: &Path) {
        if !self.checked.remove(path) {
            self.checked.insert(path.to_path_buf());
        }
    }

    /// Checks every copy but the one to keep in each set; when they are, none.
    pub fn toggle_extras(&mut self) {
        let extras = self.sets.iter().flat_map(|set| set.files.iter().skip(1));
        let extras: HashSet<PathBuf> = extras.map(|copy| copy.path.clone()).collect();
        self.checked = if !extras.is_empty() && extras.is_subset(&self.checked) {
            HashSet::new()
        } else {
            extras
        };
    }

    /// Bytes in the checked copies.
    pub fn checked_size(&self) -> u64 {
        let checked = |set: &Set| {
            let files = set.files.iter();
            files
                .filter(|copy| self.checked.contains(&copy.path))
                .count() as u64
        };
        self.sets.iter().map(|set| set.size * checked(set)).sum()
    }

    /// Why the checked copies can't go, if so: a set with every copy checked would lose its
    /// contents.
    pub fn refusal(&self) -> Option<String> {
        let whole = |set: &&Set| {
            set.files
                .iter()
                .all(|copy| self.checked.contains(&copy.path))
        };
        let sets = self.sets.iter().filter(whole).count();
        (sets > 0).then(|| {
            format!(
                "Every copy is checked in {}: leave one of each unchecked",
                say::count(sets, "set", "sets")
            )
        })
    }

    /// What is said below the list.
    pub fn status(&self) -> String {
        let Progress {
            counted,
            compared,
            to_compare,
        } = self.progress;
        let number = |n: usize| say::number(n as u64);
        if !self.done() && to_compare == 0 {
            format!("Looking… {}", say::count(counted, "file", "files"))
        } else if !self.done() {
            format!(
                "Comparing… {} of {} files",
                number(compared),
                number(to_compare)
            )
        } else if self.sets.is_empty() {
            "No duplicates here".into()
        } else {
            format!(
                "{} of duplicates; {} could be freed",
                say::count(self.sets.len(), "set", "sets"),
                say::size(self.sets.iter().map(Set::spare).sum())
            )
        }
    }

    /// The sets with a checked copy, for [`check`].
    pub fn chosen(&self) -> Vec<Pick> {
        let pick = |set: &Set| {
            let paths = set.files.iter().map(|copy| copy.path.clone());
            let (give_up, keep) = paths.partition(|path| self.checked.contains(path));
            Pick { give_up, keep }
        };
        let picks = self.sets.iter().map(pick);
        picks.filter(|pick| !pick.give_up.is_empty()).collect()
    }
}

/// What is to happen to a set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// Copies to give up.
    pub give_up: Vec<PathBuf>,
    /// Copies that stay.
    pub keep: Vec<PathBuf>,
}

/// What [`check`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// Copies that can go: each is, byte for byte, a file that stays.
    pub ready: Vec<PathBuf>,
    /// Copies that can't, and why, in words.
    pub left: Vec<(PathBuf, String)>,
}

/// Compares each copy to give up with one that stays, byte for byte: the last thing before they
/// go. For a worker. What was not compared when `cancel` was given is left.
pub fn check(picks: &[Pick], cancel: &Cancel) -> Checked {
    let pairs: Vec<(&PathBuf, &Pick)> = picks
        .iter()
        .flat_map(|pick| pick.give_up.iter().map(move |path| (path, pick)))
        .collect();
    let verdicts = parallel::map(pairs.len(), 4, cancel, |(): &mut (), at| {
        let (path, pick) = pairs.get(at)?;
        Some(verdict(path, &pick.keep, cancel))
    });
    let mut out = Checked::default();
    for ((path, _), verdict) in pairs.into_iter().zip(verdicts) {
        match verdict.flatten() {
            Some(Ok(())) => out.ready.push(path.clone()),
            Some(Err(why)) => out.left.push((path.clone(), why)),
            None => out.left.push((path.clone(), "Not compared".into())),
        }
    }
    out
}

fn verdict(path: &Path, keep: &[PathBuf], cancel: &Cancel) -> Result<(), String> {
    let mut why = "No copy of it stays".to_owned();
    for kept in keep {
        match find::same_bytes(path, kept, cancel) {
            Ok(true) => return Ok(()),
            Ok(false) => "It is no longer the same".clone_into(&mut why),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                return Err("Not compared".into());
            }
            Err(error) => why = say::error(&error),
        }
    }
    Err(why)
}

#[cfg(test)]
mod tests;
