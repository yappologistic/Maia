//! Going about the history: the whole of it, one file's, a search in either, and back to the
//! list as it was.

use std::path::{Path, PathBuf};

use maia_base::{Wake, time};

use super::{Found, Listing, Log, Query, Subject};
use crate::repository::Repository;

/// The lists of one repository's history, one of them shown. Lists that are left are kept as
/// they were, so coming back is at once and scrolls to nowhere new.
#[derive(Debug)]
pub struct Browser {
    repository: Repository,
    cache: Option<PathBuf>,
    wake: Wake,
    shown: Log,
    /// The whole history, while one file's is shown.
    whole: Option<Log>,
    /// The list that the search narrows.
    unsearched: Option<Log>,
    sought: Option<String>,
    /// The list that comes next, until it has something to show.
    fresh: Option<Log>,
    /// How many commits that has to have before.
    enough: usize,
}

impl Browser {
    /// Opens the whole history. `cache` is that of [`Listing`].
    pub fn open(repository: &Repository, cache: Option<PathBuf>, wake: &Wake) -> Self {
        let whole = Listing {
            of: Subject::Everything,
            query: None,
            cache: cache.clone(),
        };
        Self {
            shown: Log::open(repository, whole, wake),
            repository: repository.clone(),
            cache,
            wake: wake.clone(),
            whole: None,
            unsearched: None,
            sought: None,
            fresh: None,
            enough: 1,
        }
    }

    /// Puts the list that comes next in its place.
    fn settle(&mut self) {
        let Some(fresh) = self.fresh.take() else {
            return;
        };
        let is_searched = fresh.listing().query.is_some();
        let before = std::mem::replace(&mut self.shown, fresh);
        if is_searched && before.listing().query.is_none() {
            self.unsearched.get_or_insert(before);
        }
    }

    fn list(&self, of: Subject, query: Option<Query>) -> Log {
        let listing = Listing {
            of,
            query,
            cache: self.cache.clone(),
        };
        Log::open(&self.repository, listing, &self.wake)
    }

    /// The list that is shown.
    pub fn log(&self) -> &Log {
        &self.shown
    }

    /// The file whose history is shown.
    pub fn file(&self) -> Option<&Path> {
        match &self.shown.listing().of {
            Subject::File(path) => Some(path),
            Subject::Everything => None,
        }
    }

    /// The search that the list is narrowed by.
    pub fn query(&self) -> Option<&Query> {
        self.shown.listing().query.as_ref()
    }

    /// Takes in what is new.
    pub fn poll(&mut self) {
        let Some(fresh) = &mut self.fresh else {
            self.shown.poll();
            return;
        };
        fresh.poll();
        if fresh.len() >= self.enough || fresh.is_complete() {
            self.settle();
        }
    }

    /// Looks for what was typed. The list stays as it is until the first commit is found, and
    /// nothing left to look for brings it back at once.
    pub fn search(&mut self, typed: &str) {
        let query = Query::parse(typed, time::now());
        if query.is_empty() {
            return self.end_search();
        }
        let next = self.fresh.as_ref().unwrap_or(&self.shown).listing();
        if next.query.as_ref() != Some(&query) {
            self.fresh = Some(self.list(next.of.clone(), Some(query)));
            self.enough = 1;
            self.sought = None;
        }
    }

    /// The list as it was before the search.
    pub fn end_search(&mut self) {
        self.fresh.take_if(|fresh| fresh.listing().query.is_some());
        self.settle();
        if let Some(before) = self.unsearched.take() {
            self.shown = before;
            self.sought = None;
        }
    }

    /// The commits that changed one file, in place of the whole history.
    pub fn show_file(&mut self, path: &Path) {
        self.end_search();
        let list = self.list(Subject::File(path.to_owned()), None);
        let before = std::mem::replace(&mut self.shown, list);
        if before.listing().of == Subject::Everything {
            self.whole = Some(before);
        }
        self.sought = None;
    }

    /// The whole history again, where it was left.
    pub fn show_everything(&mut self) {
        self.end_search();
        if let Some(whole) = self.whole.take() {
            self.shown = whole;
            self.sought = None;
        }
    }

    /// Reads everything anew, because HEAD, a branch or a tag moved. A search stays, over the
    /// new history. The list stays as it is until the new one has come as far as `enough`
    /// commits, so that what is in sight stays there.
    pub fn reload(&mut self, enough: usize) {
        let next = self.fresh.as_ref().unwrap_or(&self.shown);
        let Listing { of, query, .. } = next.listing().clone();
        if self.whole.is_some() {
            self.whole = Some(self.list(Subject::Everything, None));
        }
        if query.is_some() {
            self.unsearched = Some(self.list(of.clone(), None));
        }
        let fresh = self.list(of, query);
        fresh.want(enough);
        (self.fresh, self.enough) = (Some(fresh), enough);
        self.sought = None;
    }

    /// Whether another list is about to come in place of this one.
    pub fn is_reloading(&self) -> bool {
        self.fresh.is_some()
    }

    /// Looks for a commit by its full name: a parent, a line of a blame, one of a comparison.
    /// A list that can't have it gives way to the one before it. Ask [`Self::sought`] after.
    pub fn seek(&mut self, hash: &str) {
        // What is read anew has everything that the list before it had, in all likelihood.
        let is_here = |log: &Log| log.pages.iter().any(|(_, p)| p.position(hash).is_some());
        if !is_here(&self.shown) {
            self.end_search();
        }
        if !is_here(&self.shown) {
            self.show_everything();
        }
        self.sought = Some(hash.to_owned());
    }

    /// Where the commit of [`Self::seek`] is; `None` when none is sought. The search for it
    /// ends once it is found or known to be nowhere.
    pub fn sought(&mut self) -> Option<Found> {
        if self.fresh.is_some() && self.sought.is_some() {
            return Some(Found::NotYet);
        }
        let found = self.shown.find(self.sought.as_deref()?);
        if found != Found::NotYet {
            self.sought = None;
        }
        Some(found)
    }
}
