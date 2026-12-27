//! What was just made is chosen, once it is listed and unless the person went on meanwhile.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{Glance, Tab};

/// Something that was made and is not listed after this long will not be: it is hidden, or gone.
const AWAITED: Duration = Duration::from_secs(5);

/// What was just made and is to be chosen.
pub(super) struct Awaited {
    paths: Vec<PathBuf>,
    since: Instant,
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
        if !self.still_holds(&awaited.before) {
            self.awaited = None;
            return;
        }
        let paths = awaited.paths.iter().map(PathBuf::as_path);
        let chosen = self.listing.find(paths);
        let is_whole = chosen.len() >= awaited.paths.len();
        if let Some(first) = chosen.first().copied()
            && (is_whole || chosen.iter().any(|id| !self.choice.marks.has(*id)))
        {
            self.choice.put_back(chosen, Some(first));
            self.glance = Some(Glance::Cursor);
            self.has_made = true;
        }
        if is_whole || !self.awaits() {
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
            since: Instant::now(),
            before,
        });
    }

    /// Whether something that was just made is still to be chosen.
    pub fn awaits(&self) -> bool {
        let since = self.awaited.as_ref().map(|it| it.since);
        since.is_some_and(|since| since.elapsed() <= AWAITED)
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
