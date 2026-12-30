//! A place that was read anew while its list is worked out. What is listed goes by the numbers of
//! the items, and those are others in another reading. So the old reading stays with the old list,
//! and both go at once: until then a click is for the item that is drawn there.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_fs::listing::Listing;
use maia_fs::view::View;

use crate::find::Inside;

use super::{AT_ONCE, Choice, Glance, Moment, Reading, Tab};

/// How long the list of the place before stays in sight at most. Most folders are read long before,
/// and nothing flashes on the way; after it the files of one place would stand under the name of
/// another.
const STAYS: Duration = Duration::from_millis(250);

/// A reading whose list is not there yet.
pub(super) struct Coming {
    listing: Listing,
    /// What is chosen in it.
    restore: Moment,
    /// What was chosen when it came. When that has changed since, it is the person's last word.
    chosen: Vec<PathBuf>,
    /// A newer one, which came while this one was being worked out. It is next, so that a folder
    /// that never rests is seen to change all the same.
    then: Option<Listing>,
}

impl Tab {
    /// What was read last.
    pub(super) fn newest(&self) -> &Listing {
        self.coming.as_ref().map_or(&self.listing, |coming| {
            coming.then.as_ref().unwrap_or(&coming.listing)
        })
    }

    /// Whether a reading waits for its list.
    pub(super) fn is_coming(&self) -> bool {
        self.coming.is_some()
    }

    /// The next list is made of the newest reading.
    pub(super) fn take_newest(&mut self) {
        if let Some(coming) = &mut self.coming
            && let Some(then) = coming.then.take()
        {
            coming.listing = then;
        }
    }

    /// Whether the list of `listing` is worked out while the one there is stays.
    pub(super) fn comes_later(&self, listing: &Listing) -> bool {
        let is_long = listing.end() > AT_ONCE && matches!(self.reading, Reading::Done);
        is_long && !self.view.items.is_empty()
    }

    /// Takes a listing read from the start, and chooses in it what was chosen before.
    pub(super) fn show(&mut self, listing: Listing) {
        let restore = self.restore.take().unwrap_or_else(|| self.moment());
        self.bring(listing, restore);
    }

    /// The same, with what is to be chosen in it.
    pub(super) fn bring(&mut self, listing: Listing, restore: Moment) {
        self.stale = true;
        if !self.comes_later(&listing) {
            (self.coming, self.building) = (None, None);
            return self.replace(listing, restore);
        }
        if self.building.is_some()
            && let Some(coming) = &mut self.coming
        {
            coming.then = Some(listing);
            self.restore = Some(restore);
            return;
        }
        self.building = None;
        self.coming = Some(Coming {
            listing,
            restore,
            chosen: self.moment().chosen,
            then: None,
        });
    }

    /// Goes to another place. Nothing in the list that is there still is chosen any more.
    pub(super) fn set_out(&mut self, to: &Path) {
        self.trip.begin(&self.path, to);
        self.trips += 1;
        self.way.get_or_insert_with(Instant::now);
        self.choice.clear();
        self.let_go();
    }

    /// How long the list of the place before may still stay in sight.
    pub(super) fn stays_for(&self) -> Option<Duration> {
        Some(STAYS.saturating_sub(self.way?.elapsed()))
    }

    /// Takes the list of the place before out of sight when this one takes long. True when it did.
    pub(super) fn leave_behind(&mut self) -> bool {
        if self.stays_for() != Some(Duration::ZERO) {
            return false;
        }
        self.view = Arc::default();
        self.version += 1;
        self.scroll = 0.0;
        let begins = self.restore.as_ref().is_none_or(|to| to.cursor.is_none());
        self.put_in_place(Listing::new(&self.path), begins);
        true
    }

    /// Goes elsewhere: nothing comes any more of what was read before.
    pub(super) fn forget_coming(&mut self) {
        if self.coming.take().is_some() {
            self.building = None;
        }
    }

    /// Items were removed: not only from what is listed.
    pub(super) fn forget_in_coming(&mut self, gone: &[PathBuf]) -> bool {
        let Some(coming) = &mut self.coming else {
            return false;
        };
        let next = coming.then.as_mut();
        next.is_some_and(|then| then.forget(gone)) | coming.listing.forget(gone)
    }

    /// Has `listing` be what is there. After a trip the keys begin at its first item when it
    /// `begins` anew.
    fn put_in_place(&mut self, listing: Listing, begins: bool) {
        self.heed_letting_go();
        self.listing = listing;
        self.reads += 1;
        if self.way.take().is_some() {
            self.trip.arrive();
            self.choice = Choice::default();
            self.choice.start_at_first(begins);
        }
    }

    /// Puts `listing` in place of the one there was, with what is chosen in it.
    pub(super) fn replace(&mut self, listing: Listing, restore: Moment) {
        // Whoever asked for another order still waits for it, and is to find the file in it.
        let is_awaited = self.listing.root() == listing.root()
            && matches!(self.glance, Some(Glance::Ordered | Glance::Cursor));
        self.put_in_place(listing, restore.cursor.is_none());
        self.choose_again(&restore);
        if !matches!(self.reading, Reading::Done) && self.listing.is_empty() {
            // The items it speaks of are still to come.
            self.restore = Some(restore);
        } else if !is_awaited {
            self.glance = Some(Glance::To(restore.scroll));
            if restore.scroll == 0.0 && restore.cursor.is_some() {
                self.glance = Some(Glance::Cursor);
            }
        }
        self.choose_awaited();
    }

    /// Lists `view`, with the reading that it is of.
    pub(super) fn land(&mut self, view: View) {
        let mut then = None;
        if let Some(coming) = self.coming.take() {
            let now = self.moment();
            let asked = self.restore.take();
            let mut restore = if now.chosen == coming.chosen {
                asked.unwrap_or(coming.restore)
            } else {
                now
            };
            // One that took long to come has an empty one in its place, which was never scrolled.
            if self.listing.root() == coming.listing.root() && !self.listing.is_empty() {
                restore.scroll = self.scroll;
            }
            self.replace(coming.listing, restore);
            then = coming.then;
        }
        self.view = Arc::new(view);
        self.version += 1;
        self.sifts = self.inside.as_ref().is_some_and(Inside::waits);
        if self.restore.is_none() && !self.uncover_made() {
            self.choice.keep_listed(&self.view);
        }
        if let Some(listing) = then {
            self.show(listing);
        }
    }
}
