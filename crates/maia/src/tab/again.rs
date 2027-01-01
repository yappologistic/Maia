//! A place that is shown already and is another one now: its view, its files, or whether it is
//! there at all.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use maia_fs::gather::{All, Gather};
use maia_fs::listing::{Batch, Listing};
use maia_fs::look::{SaveScope, ViewSettings};
use maia_fs::smart::Finder;
use maia_fs::walk::Options;

use super::{Reading, Rules, Tab, Trouble, Workshop};
use crate::place;

/// What a tab knows of a place that has changed under it.
#[derive(Default)]
pub(super) struct Again {
    /// What a walk below the folder found that takes the place of the list when it is over.
    pub(super) fresh: Option<Listing>,
    /// Whether there was more to find since that walk began.
    more: bool,
    /// The nearest folder that is there, when this one is not.
    pub(super) nearest: Option<PathBuf>,
    /// Whether it is still there is being looked at.
    asked: Option<Receiver<Option<PathBuf>>>,
    /// Whether the tab was out of sight: nobody told it what changed in its folder meanwhile.
    unwatched: bool,
    /// Whether the folders that are open in the tree are followed: only while it is one.
    pub(super) branches: bool,
}

impl Again {
    /// What is still known once the place is read from the beginning.
    pub(super) fn anew(&self) -> Self {
        Self {
            unwatched: self.unwatched,
            ..Self::default()
        }
    }
}

/// Whether nothing is at `path`. A drive that fails to answer for a moment says something else.
fn is_gone(path: &Path) -> bool {
    let why = path.metadata().map_err(|error| error.kind());
    matches!(why, Err(ErrorKind::NotFound | ErrorKind::NotADirectory))
}

/// The nearest place above `path` that is there: a folder, or an archive around it.
pub(super) fn nearest(path: &Path) -> PathBuf {
    let mut above = path.ancestors().skip(1);
    let there = above.find(|above| above.metadata().is_ok());
    there.unwrap_or(maia_base::paths::top(path)).to_path_buf()
}

impl Tab {
    /// Takes the view that was saved for a place, or the one the person last chose elsewhere.
    pub(super) fn wear(&mut self, view: Option<(ViewSettings, Option<SaveScope>)>) {
        if let Some((settings, scope)) = view {
            if self.scope.is_none() && self.free.is_none() {
                self.free = Some(self.settings.clone());
            }
            // Going about in columns, or in the stack, goes on in them: the view of a folder
            // lends its order and its groups.
            let before = std::mem::replace(&mut self.settings, settings);
            let own = &mut self.settings;
            own.column_view |= before.column_view;
            own.stack_view = (own.stack_view || before.stack_view) && !own.column_view;
            self.scope = scope;
        } else {
            if let Some(free) = self.free.take() {
                self.settings = free;
            }
            self.scope = None;
        }
        self.worn = Some(self.settings.clone());
    }

    /// Whether its view was changed since it came here or this was asked last: what came along or
    /// was lent is no change, nor is what was kept for this place meanwhile.
    pub fn view_was_changed(&mut self) -> bool {
        let is_other = self.worn.as_ref() != Some(&self.settings);
        if is_other {
            self.worn = Some(self.settings.clone());
        }
        is_other
    }

    /// The view that it has where no folder has one of its own, which is what is left of it when the
    /// window closes: a folder brings its own again.
    pub fn own_view(&self) -> &ViewSettings {
        let free = self.free.as_ref().filter(|_| self.smart.is_none());
        free.unwrap_or(&self.settings)
    }

    /// The view that it has in a place without one of its own, and that a tab made beside it has
    /// there: the Timeline, too, has its look for itself.
    pub fn view_elsewhere(&self) -> &ViewSettings {
        self.free.as_ref().unwrap_or(&self.settings)
    }

    /// The view that it goes back to elsewhere, while it has one that was lent to it.
    pub fn lent(&self) -> Option<&ViewSettings> {
        self.free.as_ref()
    }

    /// The view it has now was kept for this place and as much as `scope` says, or forgotten.
    pub fn view_is_kept(&mut self, scope: Option<SaveScope>) {
        // Places without a view of their own get back what they had, or this one.
        if scope.is_some() {
            self.free.get_or_insert_with(|| self.settings.clone());
        } else {
            self.free = None;
        }
        self.scope = scope;
    }

    /// The place lends it `view`, and keeps none for it.
    pub fn view_is_lent(&mut self, view: ViewSettings) {
        self.free.get_or_insert_with(|| self.settings.clone());
        self.scope = None;
        self.worn = Some(view.clone());
        self.settings = view;
        self.refresh();
    }

    /// The view it has now is chosen for every place without one of its own.
    pub fn view_is_for_all(&mut self) {
        if let Some(free) = &mut self.free {
            free.clone_from(&self.settings);
        }
    }

    // Below the folder.

    /// Walks below the folder for everything in it, or for what the smart folder looks for.
    pub(super) fn walk(&self, rules: &Rules, shop: &Workshop) -> Gather {
        let below = |finder: Option<Finder>| {
            let options = Options {
                hidden: true,
                other_disks: rules.other_disks,
                threads: 0,
            };
            let (path, wake) = (self.path.clone(), shop.wake.clone());
            match finder {
                Some(finder) => Gather::below(path, options, finder, wake),
                None => Gather::below(path, options, All, wake),
            }
        };
        match &self.smart {
            None => below(None),
            Some(smart) => below(Some(Finder::new(
                smart,
                Arc::clone(&rules.facts),
                Arc::clone(&rules.tags),
                Arc::clone(&rules.skip),
                maia_base::time::now(),
            ))),
        }
    }

    /// Something came into `folders`. A list of everything below one of them is made again, and
    /// stays as it is until that is done.
    pub fn came(&mut self, folders: &[PathBuf], rules: &Rules, shop: &Workshop) {
        let is_below = |folder: &PathBuf| folder.starts_with(&self.path);
        if !self.flat || !folders.iter().any(is_below) {
            return;
        }
        if matches!(self.reading, Reading::Done) {
            self.again.fresh = Some(Listing::new(&self.path));
            self.reading = Reading::Gather(self.walk(rules, shop));
        } else {
            // However much comes meanwhile, one more walk finds it.
            self.again.more = true;
        }
    }

    /// The folder is read, and is none in an archive.
    pub(super) fn put_folder(&mut self, batch: Batch) {
        self.archive = None;
        self.put(batch);
    }

    /// The walk is over.
    pub(super) fn walked(&mut self) {
        self.archive = None;
        self.unseen = None;
        if let Some(fresh) = self.again.fresh.take() {
            self.show(fresh);
        } else if let Some(restore) = self.restore.take()
            && self.choice.marks.is_empty()
        {
            // What the person chose while things were still found is their last word.
            self.choose_again(&restore);
        }
    }

    // Whether it is there.

    /// Takes in whether the folder is still there, and walks again when that is due.
    pub(super) fn take_again(&mut self, rules: &Rules, shop: &Workshop) {
        let answer = self.again.asked.as_ref().map(Receiver::try_recv);
        if let Some(Ok(gone)) = answer {
            self.again.asked = None;
            if gone.is_some() {
                self.again.nearest = gone;
            }
        }
        if self.again.more && matches!(self.reading, Reading::Done) {
            self.again.more = false;
            let own = [self.path.clone()];
            self.came(&own, rules, shop);
        }
        if self.late && self.rest().is_zero() && matches!(self.reading, Reading::Done) {
            self.read(rules, shop);
        }
    }

    /// Whether something that is not on the disk is being read, and not only once more: that is over
    /// in a moment.
    pub fn is_coming_in(&self) -> bool {
        let is_again = self.archive.is_some()
            && matches!(self.reading, Reading::Gather(_) | Reading::Archive(_));
        self.is_busy() && !self.is_real() && !is_again
    }

    /// How long the folder is still not read again for what others change.
    pub(super) fn rest(&self) -> Duration {
        let now = Instant::now();
        self.rests
            .map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    /// Reads the folder again now, or once what is being read of it is there: reading that is cut
    /// short by every change would never come to its end where changes do not.
    fn read_again(&mut self, rules: &Rules, shop: &Workshop) {
        if matches!(self.reading, Reading::Done) && self.rest().is_zero() {
            self.read(rules, shop);
        } else {
            self.late = true;
        }
    }

    /// Where to go instead, once the folder is found to be gone. A tab that is to stay shows that
    /// it is not there.
    pub fn astray(&mut self) -> Option<PathBuf> {
        let nearest = self.again.nearest.take()?;
        if !self.stays() {
            return Some(nearest);
        }
        if self.trouble.is_none() {
            self.fail(Trouble::Gone);
        }
        None
    }

    /// The tab was put back as it was left.
    pub fn put_back(&mut self) {
        self.unseen = Some(self.path.clone());
    }

    /// Whether it stays where it is without its folder: that may be on a drive which is not
    /// connected now, and nobody would find the way back.
    fn stays(&self) -> bool {
        self.pinned || self.unseen.as_ref() == Some(&self.path)
    }

    /// Whether it stays where it is until its folder is there.
    pub fn waits(&self) -> bool {
        self.trouble == Some(Trouble::Gone) && self.stays()
    }

    /// Looks whether the folder is still there.
    pub fn look_up(&mut self, shop: &Workshop) {
        if self.again.asked.is_some() || !self.is_real() {
            return;
        }
        let (send, answer) = channel();
        let (path, wake) = (self.path.clone(), shop.wake.clone());
        shop.pool.run(move || {
            let gone = is_gone(&path).then(|| nearest(&path));
            if send.send(gone).is_ok() {
                wake.wake();
            }
        });
        self.again.asked = Some(answer);
    }

    /// The items at `gone` were removed or moved away: they leave the list at once, before the
    /// folder is read again.
    pub fn forget(&mut self, gone: &[PathBuf]) {
        self.heed_letting_go();
        if self.listing.forget(gone) | self.forget_in_coming(gone) {
            self.stale = true;
        }
    }

    /// The tab is out of sight, and what changes in its folder is not told from now on.
    pub fn leave_sight(&mut self) {
        self.again.unwatched = true;
    }

    /// The tab is in sight, and its folder is watched. When it was not until now, anything may have
    /// changed in it.
    pub fn in_sight(&mut self, rules: &Rules, shop: &Workshop) {
        if std::mem::take(&mut self.again.unwatched) && !place::is_drawn(&self.path) {
            self.changed(&self.path.clone(), rules, shop);
        }
    }

    /// Something in `folder` has changed: reads it again when it is on screen.
    pub fn changed(&mut self, folder: &Path, rules: &Rules, shop: &Workshop) {
        // An archive that was written anew is another file in its folder. One that is as it was
        // is known already and costs nothing.
        let holds = |archive: &Path| archive == folder || archive.parent() == Some(folder);
        if self.archive.as_deref().is_some_and(holds)
            || folder == self.path && !self.flat
            || self.bins.iter().any(|bin| bin == folder)
        {
            self.read_again(rules, shop);
        } else if self.flat {
            // What others do below a folder is not followed: a walk can take long, and something
            // below a home folder changes all the time. But the folder itself can be gone.
            if folder == self.path {
                self.look_up(shop);
            }
        } else if self.is_tree()
            && self.open.contains(folder)
            && let Ok(below) = folder.strip_prefix(&self.path)
        {
            self.branches.read(&self.path, below.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_only_cannot_be_looked_at_is_not_gone() {
        let dir = maia_testkit::TempFolder::new();
        let (missing, odd) = (dir.path().join("a/b"), dir.path().join("odd"));
        assert!(is_gone(&missing));
        std::fs::write(dir.path().join("a"), "").unwrap();
        assert!(is_gone(&missing));
        assert!(!is_gone(dir.path()));
        // Another error than that nothing is there: the link leads to itself.
        if maia_testkit::link(&odd, &odd) {
            assert!(!is_gone(&odd));
        }
    }
}
