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
    pub(super) since: Since,
    /// What the person was at then. When it is something else by now, that stays.
    before: Held,
    /// What [`Choice::acts`](super::choice::Choice::acts) said then.
    acts: u64,
}

/// From when on it could be there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Since {
    /// When the job of this number is over.
    Job(u64),
    /// Since then.
    Then(Instant),
}

/// What a person was at in a tab: what they chose, not only came to, and what they typed to find
/// something.
#[derive(Clone, Default)]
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
            since: Since::Then(Instant::now()),
            before,
            acts: self.choice.acts(),
        });
    }

    /// The file at `path`, which was chosen, has been written anew and stays chosen. Where a system
    /// needs two steps for that, a list that was read between them does not have it. When nothing is
    /// chosen by now, only [`Self::acts`] tells whether that was the list or the person: `since` is
    /// what it said when the file was chosen. The list may have it again already, and no other one
    /// comes then.
    pub fn stays_chosen(&mut self, path: &Path, since: (u64, u64)) {
        let before = self.held();
        let is_it = before.chosen.iter().all(|chosen| chosen == path);
        let is_let_go = before.chosen.is_empty() && self.acts() != since;
        if self.awaited.is_none() && is_it && !is_let_go {
            self.stay(vec![path.to_owned()], before, Since::Then(Instant::now()));
            self.choose_awaited();
            // One that a filter hides is not chosen by itself.
            self.choice.keep_listed(&self.view);
        }
    }

    /// The same for all of `written`, which the job of the number `job` is about to write anew and of which some were
    /// chosen when the person was at `before`. It holds until [`Self::written_anew`] and a moment
    /// longer, unless the person lets go of one: that is their last word, and nothing they let go
    /// of may come back for the next command to be about.
    pub fn stay_chosen(&mut self, job: u64, written: &[PathBuf], before: &Held) {
        let chosen = &before.chosen;
        let written: HashSet<&PathBuf> = written.iter().collect();
        let is_all = !chosen.is_empty() && chosen.iter().all(|chosen| written.contains(chosen));
        let is_free = self.awaited.as_ref().is_none_or(|it| !it.is_new);
        if is_free && is_all && self.still_holds(before) {
            self.stay(
                chosen.iter().cloned().collect(),
                before.clone(),
                Since::Job(job),
            );
        }
    }

    /// The job of [`Self::stay_chosen`] is over.
    pub fn written_anew(&mut self, job: u64) {
        if let Some(awaited) = &mut self.awaited
            && awaited.since == Since::Job(job)
        {
            awaited.since = Since::Then(Instant::now());
        }
    }

    /// Which tab this is, and how often the person chose or let go of something in it.
    pub fn acts(&self) -> (u64, u64) {
        (self.id, self.choice.acts())
    }

    fn stay(&mut self, paths: Vec<PathBuf>, before: Held, since: Since) {
        self.awaited = Some(Awaited {
            paths,
            is_new: false,
            since,
            before,
            acts: self.choice.acts(),
        });
    }

    /// Has nothing stay chosen that the person let go of. To be asked before the list changes: the
    /// next one may not have the file, and then says nothing about it. Nor does an empty choice tell
    /// whether something else was chosen in between.
    pub(super) fn heed_letting_go(&mut self) {
        if let Some(awaited) = self.awaited.take()
            && (awaited.is_new
                || awaited.acts == self.choice.acts() && self.still_holds(&awaited.before))
        {
            self.awaited = Some(awaited);
        }
    }

    /// The person goes elsewhere, and what was chosen here is no longer.
    pub(super) fn let_go(&mut self) {
        self.awaited.take_if(|awaited| !awaited.is_new);
    }

    /// What was just made is not chosen any more once it comes. A menu or a dialog opens, and is
    /// about what is chosen now.
    pub fn choose_no_other(&mut self) {
        self.awaited.take_if(|awaited| awaited.is_new);
    }

    /// Whether something that was just made is still to be chosen.
    pub fn awaits(&self) -> bool {
        self.awaited.as_ref().is_some_and(|it| match it.since {
            Since::Job(_) => true,
            Since::Then(since) => since.elapsed() <= AWAITED,
        })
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
