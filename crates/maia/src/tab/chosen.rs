//! What is chosen in a tab and where the keyboard is, for the keys and for what is done to files.

use std::path::{Path, PathBuf};

use super::{Glance, Moment, Reach, Step, Tab};
use crate::list::Mode;

impl Tab {
    /// Whether keys and commands are for what is chosen: a page may hide it, or have the
    /// keyboard beside it.
    pub fn shows_choice(&self) -> bool {
        !self.page_has_keys() || self.page.as_ref().is_some_and(|page| page.shows_choice())
    }

    /// Whether anything is chosen, or the keyboard is at something, where it can be seen.
    pub fn has_targets(&self) -> bool {
        self.shows_choice() && (!self.choice.marks.is_empty() || self.choice.cursor.is_some())
    }

    /// The numbers of the items that are chosen, or of the one the keyboard is at, in the order
    /// they are listed.
    pub fn meant(&self) -> Vec<u32> {
        self.choice.targets(&self.view)
    }

    /// The first `most` of them, and how many there are, at once however many that is.
    pub fn first_meant(&self, most: usize) -> (Vec<u32>, usize) {
        self.choice.first_targets(&self.view, most)
    }

    /// Whether the item `id` is one of them.
    pub fn is_meant(&self, id: u32) -> bool {
        let (choice, is_at) = (&self.choice, self.choice.cursor == Some(id));
        self.view.has(id) && (choice.marks.has(id) || choice.marks.is_empty() && is_at)
    }

    /// The items something is done to: the ones chosen, or the one the keyboard is at. None while
    /// a page hides them, for nothing may be done to a file that nobody sees.
    pub fn targets(&self) -> Vec<PathBuf> {
        if !self.shows_choice() {
            return Vec::new();
        }
        self.paths(self.meant())
    }

    /// The item that stands in front in a view which has one there, chosen or not.
    pub fn in_front(&self) -> Option<u32> {
        let from = || self.choice.from().filter(|id| self.view.has(*id));
        (self.mode() == Mode::Stack)
            .then(|| from().or_else(|| self.view.items.first().copied()))
            .flatten()
    }

    /// The item that is meant while nothing is chosen, by what opens it.
    pub fn first(&self) -> Option<u32> {
        if !self.is_here() {
            return None;
        }
        let is_free = self.choice.cursor.is_none() && self.choice.marks.is_empty();
        let front = self.in_front().filter(|_| is_free);
        front.or_else(|| self.choice.first(&self.view))
    }

    /// The first that the filter found, while nothing is chosen and it is seen. Whoever typed a name
    /// there means it, but not what the letters before it had found.
    pub fn found(&self) -> Option<u32> {
        let is_seen = self.shows_choice() && !self.is_sifting();
        self.first()
            .filter(|_| is_seen && !self.filter.text.is_empty())
    }

    /// Where the keyboard is, with the item that is meant while it is nowhere.
    pub fn at(&self) -> Option<u32> {
        self.choice.cursor.or_else(|| self.first())
    }

    /// Moves the keyboard and shows where it came to.
    pub fn step(&mut self, step: Step, reach: Reach) {
        if !self.is_here() {
            return;
        }
        if let Some(front) = self.in_front() {
            self.choice.go_on_from(Some(front));
        }
        if self.choice.go(&self.view, step, reach) {
            self.glance = Some(Glance::Cursor);
        }
    }

    /// Chooses all that is listed.
    pub fn choose_all(&mut self) {
        if self.is_here() {
            self.choice.add(&self.view, 0..self.view.items.len());
        }
    }

    /// Chooses what is not chosen, and nothing else.
    pub fn invert(&mut self) {
        if self.is_here() {
            self.choice.invert(&self.view);
        }
    }

    /// Chooses the item at `path` alone and shows it, now or once it is read.
    pub fn choose_path(&mut self, path: &Path) {
        let found = self
            .listing
            .find([path])
            .first()
            .copied()
            .filter(|id| self.view.has(*id));
        if let Some(id) = found {
            self.choice.only(id);
            self.glance = Some(Glance::Cursor);
        } else {
            self.restore = Some(Moment::at(self.path.clone(), path.to_owned()));
        }
    }

    /// Goes to the next name that begins with `typed`, in small letters. The same letter again goes
    /// on to the one after it.
    pub fn jump_to(&mut self, typed: &str) {
        if !self.is_here() {
            return;
        }
        let first = typed.chars().next();
        let is_one = typed.chars().all(|letter| Some(letter) == first);
        let wanted = match first {
            Some(letter) if is_one => typed.get(..letter.len_utf8()).unwrap_or(typed),
            _ => typed,
        };
        let here = self.choice.cursor.and_then(|id| self.view.place(id));
        let from = here.map_or(0, |here| here + usize::from(is_one));
        let begins = |id: &&u32| {
            let item = self.item(**id);
            item.is_some_and(|item| begins_with(&item.text(), wanted))
        };
        let (before, after) = self.view.items.split_at(from.min(self.view.items.len()));
        if let Some(id) = after.iter().chain(before).find(begins).copied() {
            self.choice.only(id);
            self.glance = Some(Glance::Cursor);
        }
    }
}

/// Whether `name` begins with `wanted`, which is in small letters.
fn begins_with(name: &str, wanted: &str) -> bool {
    let mut letters = name.chars().flat_map(char::to_lowercase);
    wanted.chars().all(|letter| letters.next() == Some(letter))
}
