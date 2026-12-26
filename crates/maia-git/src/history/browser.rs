//! Going about the history: the whole of it, one file's, a search in either, and back to the
//! list as it was.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::{Wake, time};

use super::{Found, Listing, Log, Query, Subject};
use crate::repository::Repository;

/// How long typing pauses before a search begins.
const PAUSE: Duration = Duration::from_millis(250);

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
    /// What was typed, and since when, until the search for it has begun.
    typed: Option<(String, Instant)>,
    sought: Option<String>,
    /// The list that was read anew, until it has something to show.
    fresh: Option<Log>,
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
            typed: None,
            sought: None,
            fresh: None,
        }
    }

    /// Puts what was read anew in its place, before another list comes there.
    fn settle(&mut self) {
        if let Some(fresh) = self.fresh.take() {
            self.shown = fresh;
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

    /// Takes in what is new. Returns how soon to call this again even without a wake, which is
    /// so while a search waits for the typing to pause.
    pub fn poll(&mut self, now: Instant) -> Option<Duration> {
        if let Some(fresh) = &mut self.fresh {
            fresh.poll();
            if !fresh.is_empty() || fresh.is_complete() {
                self.shown = self.fresh.take()?;
            }
        } else {
            self.shown.poll();
        }
        let (_, since) = self.typed.as_ref()?;
        let left = PAUSE.saturating_sub(now.saturating_duration_since(*since));
        if !left.is_zero() {
            return Some(left);
        }
        let (typed, _) = self.typed.take()?;
        self.narrow(&typed);
        None
    }

    /// Something was typed in the search. It begins once typing pauses; nothing left to look
    /// for brings the list back at once.
    pub fn search(&mut self, typed: &str, now: Instant) {
        if Query::parse(typed, time::now()).is_empty() {
            self.end_search();
        } else {
            self.typed = Some((typed.to_owned(), now));
        }
    }

    fn narrow(&mut self, typed: &str) {
        let query = Query::parse(typed, time::now());
        if self.query() == Some(&query) {
            return;
        }
        let list = self.list(self.shown.listing().of.clone(), Some(query));
        self.settle();
        let before = std::mem::replace(&mut self.shown, list);
        self.unsearched.get_or_insert(before);
        self.sought = None;
    }

    /// The list as it was before the search.
    pub fn end_search(&mut self) {
        self.typed = None;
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
    /// new history. The list stays as it is until the new one has begun.
    pub fn reload(&mut self) {
        let Listing { of, query, .. } = self.shown.listing().clone();
        if self.whole.is_some() {
            self.whole = Some(self.list(Subject::Everything, None));
        }
        if self.unsearched.is_some() {
            self.unsearched = Some(self.list(of.clone(), None));
        }
        self.fresh = Some(self.list(of, query));
        self.sought = None;
    }

    /// Whether the list is being read anew.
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
