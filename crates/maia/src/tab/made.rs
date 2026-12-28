//! What was just made is chosen, once it is listed and unless the person went on meanwhile. What was
//! chosen and is written anew stays so.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{Glance, Tab};

/// Something that was made and is not listed after this long will not be: it is hidden, or gone.
const AWAITED: Duration = Duration::from_secs(5);

/// What was just made and is to be chosen.
pub(super) struct Awaited {
    paths: Vec<PathBuf>,
    /// It is to be seen as well. What was there before is only to be chosen as it was.
    is_new: bool,
    /// Since when it could be there. Nothing while the job that writes it is not over.
    since: Option<Instant>,
    /// What the person was at then. When it is something else by now, that stays.
    before: Held,
}

/// What a person was at in a tab: what they chose, not only came to, and what they typed to find
/// something.
#[derive(Clone)]
pub struct Held {
    chosen: HashSet<PathBuf>,
    filter: String,
}

impl Tab {
    /// Chooses what was just made, once it is there. It may be a listing or two away: the folder
    /// was perhaps being read when the change began, or in the middle of it.
    pub(super) fn choose_awaited(&mut self) {
        let Some(awaited) = &self.awaited else {
            return;
        };
        let is_new = awaited.is_new;
        if !self.still_holds(&awaited.before) {
            self.awaited = None;
            return;
        }
        let paths = awaited.paths.iter().map(PathBuf::as_path);
        let chosen = self.listing.find(paths);
        let is_whole = chosen.len() >= awaited.paths.len();
        if let Some(first) = chosen.first().copied()
            && (is_whole && is_new || chosen.iter().any(|id| !self.choice.marks.has(*id)))
        {
            self.choice.put_back(chosen, Some(first));
            if is_new {
                self.glance = Some(Glance::Cursor);
                self.has_made = true;
            }
        }
        // What was there before can be gone from one more listing.
        if is_whole && is_new || !self.awaits() {
            self.awaited = None;
            return;
        }
        let held = self.held();
        if let Some(awaited) = &mut self.awaited {
            awaited.before = held;
        }
    }

    /// Empties the filter when it hides what was just made and is chosen: whoever makes something
    /// is to see it. True when it did.
    pub(super) fn uncover_made(&mut self) -> bool {
        let is_hidden = std::mem::take(&mut self.has_made)
            && !self.filter.text.is_empty()
            && !self.choice.marks.iter().any(|id| self.view.has(id));
        if is_hidden {
            self.drop_filter();
            self.glance = Some(Glance::Cursor);
        }
        is_hidden
    }

    /// Chooses the items at `paths`, which were just made, once they are read.
    pub fn choose_when_read(&mut self, paths: &[PathBuf]) {
        let before = self.held();
        self.awaited = (!paths.is_empty()).then(|| Awaited {
            paths: paths.to_vec(),
            is_new: true,
            since: Some(Instant::now()),
            before,
        });
    }

    /// The file at `path`, which was chosen, has been written anew and stays chosen. Where a system
    /// needs two steps for that, a list that was read between them does not have it.
    pub fn stays_chosen(&mut self, path: &Path) {
        let before = self.held();
        if self.awaited.is_none() && before.chosen.iter().all(|chosen| chosen == path) {
            self.stay(vec![path.to_owned()], before, Some(Instant::now()));
        }
    }

    /// The same for all of `written`, which a job is about to write anew and of which some were
    /// chosen when the person was at `before`. It holds until [`Self::written_anew`] and a moment
    /// longer, unless the person lets go of one: that is their last word, and nothing they let go
    /// of may come back for the next command to be about.
    pub fn stay_chosen(&mut self, written: &[PathBuf], before: &Held) {
        let chosen = &before.chosen;
        let is_all = !chosen.is_empty() && chosen.iter().all(|chosen| written.contains(chosen));
        let is_free = self.awaited.as_ref().is_none_or(|it| !it.is_new);
        if is_free && is_all && self.still_holds(before) {
            self.stay(chosen.iter().cloned().collect(), before.clone(), None);
        }
    }

    /// The job of [`Self::stay_chosen`] is over.
    pub fn written_anew(&mut self) {
        if let Some(awaited) = &mut self.awaited {
            awaited.since.get_or_insert_with(Instant::now);
        }
    }

    fn stay(&mut self, paths: Vec<PathBuf>, before: Held, since: Option<Instant>) {
        self.awaited = Some(Awaited {
            paths,
            is_new: false,
            since,
            before,
        });
    }

    /// Has nothing stay chosen that the person let go of. To be asked before the list changes: the
    /// next one may not have the file, and then says nothing about it.
    pub(super) fn heed_letting_go(&mut self) {
        if let Some(awaited) = self.awaited.take()
            && (awaited.is_new || self.still_holds(&awaited.before))
        {
            self.awaited = Some(awaited);
        }
    }

    /// The person goes elsewhere, and what was chosen here is no longer.
    pub(super) fn let_go(&mut self) {
        self.awaited.take_if(|awaited| !awaited.is_new);
    }

    /// Whether something that was just made is still to be chosen.
    pub fn awaits(&self) -> bool {
        let is_near = |since: Instant| since.elapsed() <= AWAITED;
        let awaited = self.awaited.as_ref();
        awaited.is_some_and(|it| it.since.is_none_or(is_near))
    }

    /// What the person is at now.
    pub fn held(&self) -> Held {
        Held {
            chosen: self.paths(self.choice.marks.iter()).into_iter().collect(),
            filter: self.filter.text.clone(),
        }
    }

    /// Whether the person is still at what they were at `before`. What is no longer there says
    /// nothing: it was not the person who let go of it. Nor does a filter that is empty by now,
    /// which hides nothing.
    pub fn still_holds(&self, before: &Held) -> bool {
        if !self.filter.text.is_empty() && self.filter.text != before.filter {
            return false;
        }
        let listed = self
            .listing
            .find(before.chosen.iter().map(PathBuf::as_path));
        let marks = self.choice.marks.iter();
        let now: Vec<u32> = marks.filter(|id| self.item(*id).is_some()).collect();
        now.len() == listed.len() && listed.iter().all(|id| self.choice.marks.has(*id))
    }
}
