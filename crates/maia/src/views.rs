//! Ways to look at a folder other than its list: a column for every folder on the way, one item at
//! a time, and its pictures by the day they were taken.

pub mod calendar;
pub mod columns;
pub mod stack;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rune::Tx;

use crate::app::App;
use crate::panels::Id;
use crate::tab::{Rules, Workshop};
use columns::Strip;

/// What these views keep besides what is in the tabs.
#[derive(Default)]
pub struct Views {
    /// The columns beside the list, by the number of the tab.
    strips: HashMap<u64, Strip>,
    /// What the stacks remember.
    stacks: stack::Stacks,
}

impl Views {
    /// Whether something is being read for them.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        self.strips.values().any(Strip::is_busy)
    }

    /// The folders that are shown besides those of the tabs.
    pub fn watched(&self) -> impl Iterator<Item = &PathBuf> {
        self.strips.values().flat_map(Strip::folders)
    }

    /// The folders of [`Views::watched`] are watched from now on, and no others are: those that come
    /// back are read again.
    pub fn rewatched(&mut self, rules: &Rules, shop: &Workshop) {
        for strip in self.strips.values_mut() {
            strip.rewatched(rules, shop);
        }
    }

    /// Something in `folder` has changed.
    pub fn changed(&mut self, folder: &Path, rules: &Rules, shop: &Workshop) {
        for strip in self.strips.values_mut() {
            strip.changed(folder, rules, shop);
        }
    }

    /// What lists show has changed for all of them.
    pub fn refresh(&mut self) {
        self.strips.values_mut().for_each(Strip::refresh);
    }
}

impl App {
    /// What is chosen in the panel `id` has changed, or where it is: what stands beside the list
    /// follows.
    pub fn choice_moved(&mut self, id: Id) {
        self.pick_follows();
        self.turn_strip(id);
        self.stack_seen(id);
    }

    /// Whether nothing is being read for these views any more.
    #[cfg(any(test, feature = "pictures"))]
    pub fn views_settled(&mut self) -> bool {
        let panels: Vec<Id> = self.panels.iter().map(|panel| panel.id).collect();
        for id in panels {
            self.turn_strip(id);
        }
        !self.views.is_busy()
    }

    /// Takes in what was read for these views. True when something on screen has changed.
    pub fn poll_views(&mut self, tx: &mut Tx) -> bool {
        let panels: Vec<Id> = self.panels.iter().map(|panel| panel.id).collect();
        for id in panels {
            self.stack_seen(id);
        }
        self.poll_strips(tx)
    }
}
