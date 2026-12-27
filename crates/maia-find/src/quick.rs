//! Any file of the project a folder is in, by a few letters of its path.
//!
//! The project's files come from git, tracked and new and not ignored, or outside a repository
//! from a walk that leaves out hidden folders and build output. With nothing typed, the
//! project's files opened last come first.

mod paths;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use maia_base::Wake;
use maia_base::work::{Cancel, CancelOnDrop, Pool, lock, start};

use crate::project::{self, Git};
use paths::{Matches, Paths};

/// Files listed at most: past this a "project" is a home folder or a disk.
pub const MAX_FILES: usize = 200_000;
/// Rows kept for a query; no one scrolls further.
pub const SHOWN: usize = 200;

#[derive(Debug)]
struct Listed {
    root: PathBuf,
    paths: Paths,
}

#[derive(Debug, Default)]
struct Shared {
    listed: OnceLock<Listed>,
    /// The best matches, with what was asked for.
    answer: Mutex<Option<(String, Vec<u32>)>>,
    /// Every match of the last question, to begin the next one from.
    all: Mutex<Option<Matches>>,
}

/// The files of a project and what matches the letters typed. Dropping it stops its work.
#[derive(Debug)]
pub struct QuickOpen {
    shared: Arc<Shared>,
    wake: Wake,
    pool: Pool,
    query: String,
    /// The question being answered, or answered in `hits`.
    asked: Option<String>,
    asking: CancelOnDrop,
    /// The last answer, with its question.
    hits: Option<(String, Vec<u32>)>,
    /// What is shown while nothing is asked.
    first: Vec<u32>,
    recent: Vec<PathBuf>,
    /// The files are listed, and `first` is made of them.
    seen: bool,
    _listing: CancelOnDrop,
}

impl QuickOpen {
    /// Starts listing the project around `folder`. `recent` are files opened lately anywhere, the
    /// newest first. Without `git` even a repository is walked.
    pub fn start(
        folder: PathBuf,
        home: PathBuf,
        git: Option<Git>,
        recent: Vec<PathBuf>,
        wake: Wake,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let cancel = Cancel::new();
        let (theirs, until, told) = (Arc::clone(&shared), cancel.clone(), wake.clone());
        start("quick open", move || {
            let root = project::root(&folder, &home);
            let paths = Paths::list(&root, &home, git.as_ref(), &until);
            let _ = theirs.listed.set(Listed { root, paths });
            told.wake();
        });
        Self {
            shared,
            wake,
            pool: Pool::new("quick match", 1),
            query: String::new(),
            asked: None,
            asking: CancelOnDrop::default(),
            hits: None,
            first: Vec::new(),
            recent,
            seen: false,
            _listing: CancelOnDrop(cancel),
        }
    }

    fn listed(&self) -> Option<&Listed> {
        self.shared.listed.get().filter(|_| self.seen)
    }

    /// The top of the project, once its files are listed.
    pub fn root(&self) -> Option<&Path> {
        self.listed().map(|listed| &*listed.root)
    }

    /// How many files there are, once listed. [`MAX_FILES`] means that there may be more.
    pub fn count(&self) -> Option<usize> {
        self.listed().map(|listed| listed.paths.len())
    }

    /// Looks for `query`. The rows stay those of the last question until this one is answered.
    pub fn ask(&mut self, query: &str) {
        query.trim().clone_into(&mut self.query);
        if self.query.is_empty() {
            // What comes next has nothing to do with it.
            (self.asked, self.hits) = (None, None);
        }
        self.go_on();
    }

    /// Takes in what is new. True when the rows may have changed.
    pub fn poll(&mut self) -> bool {
        let Some(all) = self.shared.listed.get() else {
            return false;
        };
        let listed = !std::mem::replace(&mut self.seen, true);
        if listed {
            self.first = first(all, &self.recent);
        }
        self.go_on();
        let answer = lock(&self.shared.answer).take();
        let answer = answer.filter(|(query, _)| self.asked.as_ref() == Some(query));
        let answered = answer.is_some();
        self.hits = answer.or_else(|| self.hits.take());
        listed || answered
    }

    /// Starts the work on the question typed, unless that is under way or done.
    fn go_on(&mut self) {
        if !self.seen || self.query.is_empty() || self.asked.as_ref() == Some(&self.query) {
            return;
        }
        self.asked = Some(self.query.clone());
        // The one before is of no use to anyone now.
        self.pool.clear();
        self.asking = CancelOnDrop::default();
        let (cancel, query) = (self.asking.0.clone(), self.query.clone());
        let (shared, wake) = (Arc::clone(&self.shared), self.wake.clone());
        self.pool.run(move || {
            let Some(listed) = shared.listed.get() else {
                return;
            };
            let before = lock(&shared.all).take();
            let Some((all, best)) = listed.paths.rank(&query, before.as_ref(), &cancel) else {
                // Still right for whatever it was made for.
                *lock(&shared.all) = before;
                return;
            };
            *lock(&shared.all) = Some(all);
            *lock(&shared.answer) = Some((query, best));
            wake.wake();
        });
    }

    /// The paths to show, from the project's top, best first.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Path> {
        let paths = self.listed().map(|listed| &listed.paths);
        let rows = if self.query.is_empty() {
            self.first.as_slice()
        } else {
            self.hits.as_ref().map_or(&[][..], |(_, hits)| hits)
        };
        rows.iter()
            .map(move |row| paths.map_or(Path::new(""), |paths| paths.get(*row)))
    }

    /// Whether the rows are not yet those of the question asked last.
    pub fn is_waiting(&self) -> bool {
        let answered = self.hits.as_ref().map_or("", |(query, _)| query);
        !self.seen || answered != self.query
    }

    /// What is said where the rows would be, when there are none.
    pub fn empty_note(&self) -> &'static str {
        match self.count() {
            None => "Listing the project's files…",
            Some(0) => "No files in this project",
            Some(_) if self.hits.is_some() => "No file by that name",
            // The answer is on its way.
            Some(_) => "",
        }
    }
}

/// The files opened lately and then the others, as they are listed.
fn first(Listed { root, paths }: &Listed, recent: &[PathBuf]) -> Vec<u32> {
    let recent = recent.iter().filter_map(|path| {
        let path = path.strip_prefix(root).ok()?;
        paths.find(path)
    });
    let mut rows: Vec<u32> = Vec::with_capacity(SHOWN);
    for place in recent.chain(0..paths.len() as u32) {
        if rows.len() == SHOWN {
            break;
        }
        if !rows.contains(&place) {
            rows.push(place);
        }
    }
    rows
}

#[cfg(test)]
mod tests;
