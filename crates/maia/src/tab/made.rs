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
    /// What was chosen then. When something else is by now, that stays.
    before: HashSet<PathBuf>,
}

impl Tab {
    /// Chooses what was just made, once it is there. It may be a listing or two away: the folder
    /// was perhaps being read when the change began, or in the middle of it.
    pub(super) fn choose_awaited(&mut self) {
        let Some(awaited) = &self.awaited else {
            return;
        };
        if !self.still_chooses(&awaited.before) {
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
        }
        if is_whole || !self.awaits() {
            self.awaited = None;
            return;
        }
        let marked = self.marked();
        if let Some(awaited) = &mut self.awaited {
            awaited.before = marked;
        }
    }

    /// Chooses the items at `paths`, which were just made, once they are read.
    pub fn choose_when_read(&mut self, paths: &[PathBuf]) {
        let before = self.marked();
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

    /// Where the items are that the person chose, not only came to.
    pub fn marked(&self) -> HashSet<PathBuf> {
        self.paths(self.choice.marks.iter()).into_iter().collect()
    }

    /// Whether what is chosen is still what is in `before`. What is no longer there says nothing:
    /// it was not the person who let go of it.
    pub fn still_chooses(&self, before: &HashSet<PathBuf>) -> bool {
        let listed = self.listing.find(before.iter().map(PathBuf::as_path));
        let marks = self.choice.marks.iter();
        let now: Vec<u32> = marks.filter(|id| self.item(*id).is_some()).collect();
        now.len() == listed.len() && listed.iter().all(|id| self.choice.marks.has(*id))
    }
}
