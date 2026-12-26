//! The history: commits with their place in the graph, read page by page as the list is
//! scrolled, for the whole repository or one file, and narrowed by a search.

mod browser;
mod lanes;
mod page;
mod reader;
mod search;
mod shortcut;

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::PathBuf;

use maia_base::Wake;

pub use browser::Browser;
pub use lanes::{LANES, LaneSet, Row};
pub(crate) use page::Page;
pub use page::{Commit, Label, Ref, RefKind};
pub(crate) use page::{FORMAT, records};
pub use search::{Query, starting_text};

use crate::git::Git;
use crate::repository::Repository;
use reader::Reader;

/// Which commits a list is of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Subject {
    /// Every commit on a branch, a remote's branch or a tag, as a graph.
    #[default]
    Everything,
    /// Those on HEAD that changed one file, back through its renames. The path is from the top
    /// of the work tree.
    File(PathBuf),
}

/// What a list of commits shows.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    /// Which commits.
    pub of: Subject,
    /// Only those that this finds.
    pub query: Option<Query>,
    /// A folder of Maia's cache for what makes long histories open quickly the next time. Up
    /// to a hundred megabytes for the very largest.
    pub cache: Option<PathBuf>,
}

/// A list of commits, newest first, that grows as it is looked at. Nothing here blocks.
#[derive(Debug)]
pub struct Log {
    listing: Listing,
    reader: Reader,
    /// Each page with the place of its first commit.
    pages: Vec<(usize, Page)>,
    len: usize,
    end: Option<Result<(), String>>,
    /// The furthest commit asked for by [`Log::want`].
    wanted: Cell<usize>,
}

/// What every branch and tag is at, and what HEAD is on, as one number. It is another one once
/// any of them has moved, so a history that was read before is out of date. Blocks: for a worker.
pub fn tips(repository: &Repository) -> io::Result<u64> {
    let git = Git::open(repository)?;
    let refs = git.ask(["for-each-ref", "--format=%(objectname) %(refname)"])?;
    let head = [
        git.line(["symbolic-ref", "-q", "HEAD"]).ok().flatten(),
        git.line(["rev-parse", "-q", "--verify", "HEAD"])
            .ok()
            .flatten(),
    ];
    let mut hasher = DefaultHasher::new();
    (refs, head).hash(&mut hasher);
    Ok(hasher.finish())
}

/// Where a commit is in a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// At this place.
    At(usize),
    /// Further down than was read. More is being read; ask again when there is news.
    NotYet,
    /// Not in this list.
    Nowhere,
}

impl Log {
    /// Starts reading. `wake` is called whenever [`Self::poll`] has something new.
    pub fn open(repository: &Repository, listing: Listing, wake: &Wake) -> Self {
        Self {
            reader: Reader::start(repository, listing.clone(), wake),
            listing,
            pages: Vec::new(),
            len: 0,
            end: None,
            wanted: Cell::new(0),
        }
    }

    /// Takes in what was read since the last time; true when there is anything new.
    pub fn poll(&mut self) -> bool {
        if self.end.is_some() {
            return false;
        }
        let (pages, end) = self.reader.take();
        let news = !pages.is_empty() || end.is_some();
        for page in pages {
            let first = self.len;
            self.len += page.len();
            self.pages.push((first, page));
        }
        self.end = end;
        news
    }

    /// Asks for commits up to the place `at`. Called with the last one in view and some more,
    /// it keeps the list ahead of the scrolling.
    pub fn want(&self, at: usize) {
        if at >= self.len.max(self.wanted.get()) && self.end.is_none() {
            let most = at.saturating_add(1);
            self.wanted.set(most);
            self.reader.want(most);
        }
    }

    /// Commits read so far.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether none was read yet, or there is none.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether these are all.
    pub fn is_complete(&self) -> bool {
        self.end.is_some()
    }

    /// Why reading stopped early, in plain words.
    pub fn trouble(&self) -> Option<&str> {
        self.end.as_ref()?.as_ref().err().map(String::as_str)
    }

    /// What it is a list of.
    pub fn listing(&self) -> &Listing {
        &self.listing
    }

    /// Whether its commits form a graph. One file's commits and those a search finds do not:
    /// their parents may not be among them, so they go down one line.
    pub fn is_graph(&self) -> bool {
        self.listing.of == Subject::Everything && self.listing.query.is_none()
    }

    /// The commit at a place.
    pub fn get(&self, at: usize) -> Option<Commit<'_>> {
        let page = self.pages.partition_point(|&(first, _)| first <= at);
        let (first, page) = self.pages.get(page.checked_sub(1)?)?;
        page.get(at - first)
    }

    /// The row of the graph at a place, or of the one line.
    pub fn row(&self, at: usize) -> Row {
        if self.is_graph() {
            return self.get(at).map(Commit::row).unwrap_or_default();
        }
        let has_more = at + 1 < self.len || !self.is_complete();
        Row::on_a_line(at > 0, has_more)
    }

    /// Where the commit called `hash` is, asking for more of the list until it turns up.
    pub fn find(&self, hash: &str) -> Found {
        for (first, page) in &self.pages {
            if let Some(at) = page.position(hash) {
                return Found::At(first + at);
            }
        }
        if self.is_complete() {
            return Found::Nowhere;
        }
        self.want(self.len);
        Found::NotYet
    }
}

#[cfg(test)]
mod tests;
