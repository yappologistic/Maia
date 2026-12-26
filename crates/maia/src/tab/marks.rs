//! What git says of the files in a tab: their marks, those it ignores, and the list of only
//! those that changed.

use std::path::{PathBuf, is_separator};
use std::sync::Arc;

use maia_fs::listing::Item;
use maia_fs::view::Pick;
use maia_git::status::{Mark, Status};

use super::Tab;

/// The status of the work tree that a tab is in.
#[derive(Clone)]
pub struct InTree {
    /// As git last gave it.
    pub status: Arc<Status>,
    /// The folder it was looked up for.
    folder: PathBuf,
    /// Whether ignored files are left out of the list.
    hides: bool,
}

impl InTree {
    fn is_like(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.status, &other.status)
            && self.folder == other.folder
            && self.hides == other.hides
    }
}

/// The path of `item` below the folder that is listed, as git writes it.
fn below(item: &Item<'_>) -> Vec<u8> {
    let folder = item.folder().as_os_str().as_encoded_bytes();
    let mut path = Vec::with_capacity(folder.len() + 1 + item.name().len());
    if !folder.is_empty() {
        let is_between = |byte: &u8| is_separator(char::from(*byte));
        path.extend(
            folder
                .iter()
                .map(|byte| if is_between(byte) { b'/' } else { *byte }),
        );
        path.push(b'/');
    }
    path.extend_from_slice(item.name());
    path
}

impl Tab {
    /// Takes in what git says now; `hides` leaves out what it ignores. True when that is news.
    pub fn set_status(&mut self, status: Option<Arc<Status>>, hides: bool) -> bool {
        let new = status.map(|status| InTree {
            status,
            folder: self.path.clone(),
            hides,
        });
        let is_same = match (&self.git, &new) {
            (None, None) => true,
            (Some(old), Some(new)) => old.is_like(new),
            _ => false,
        };
        if is_same {
            return false;
        }
        let without = new
            .as_ref()
            .filter(|new| new.hides)
            .map(|new| new.status.ignored_below(&new.folder).collect())
            .map(Arc::new);
        let is_other = without != self.without;
        self.without = without;
        self.git = new;
        self.version += 1;
        if self.only_changed && self.git.is_none() {
            self.only_changed = false;
            self.refresh();
        } else if self.only_changed || is_other {
            self.refresh();
        }
        true
    }

    /// The tab has gone to another folder. What is known of a work tree holds in all of it until
    /// there is something newer, so that nothing flickers on the way through.
    pub(super) fn carry_status(&mut self) {
        let old = self.git.take();
        self.without = None;
        let kept = old.filter(|old| self.is_real() && self.path.starts_with(old.status.root()));
        match kept {
            Some(old) => {
                self.set_status(Some(old.status), old.hides);
            }
            None => self.only_changed = false,
        }
    }

    /// The status of the work tree the tab is in, as last read.
    pub fn status(&self) -> Option<&Arc<Status>> {
        self.git.as_ref().map(|git| &git.status)
    }

    /// What happened to the item `id` since the last commit.
    pub fn mark_of(&self, id: u32) -> Option<Mark> {
        let status = self.status()?;
        let item = self.item(id)?;
        status.folder(&self.path).mark(&below(&item))
    }

    /// Whether the item `id` is drawn faint: it only leads to a match, or git ignores it.
    pub fn is_faint(&self, id: u32) -> bool {
        self.view.dimmed.has(id)
            || self.status().is_some_and(|status| {
                self.item(id)
                    .is_some_and(|item| status.folder(&self.path).is_ignored(&below(&item)))
            })
    }

    /// Lists only what changed, or everything again.
    pub fn show_only_changed(&mut self, on: bool) {
        self.only_changed = on;
        self.refresh();
    }

    /// What the list lets through: what `given` does, and only what changed when that is asked.
    pub(super) fn picks(&self, given: Option<&Pick>) -> Option<Pick> {
        let Some(status) = self.status().filter(|_| self.only_changed) else {
            return given.cloned();
        };
        let (status, folder, given) = (Arc::clone(status), self.path.clone(), given.cloned());
        Some(Arc::new(move |item: &Item<'_>| {
            given.as_ref().is_none_or(|given| given(item))
                && status.folder(&folder).mark(&below(item)).is_some()
        }))
    }
}
