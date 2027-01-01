//! How a tab's list is shown: its filter, order, groups, columns and tree, and the working out
//! of the list from them.

use std::mem::discriminant;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use maia_base::people;
use maia_base::work::Cancel;
use maia_fs::look::{Column, GroupBy, SortKey};
use maia_fs::query::Filter;
use maia_fs::view::{Ask, Shape, build};
use rune::TextEdit;

use super::{AT_ONCE, Building, Glance, Moment, PACE, Reading, Rules, Tab, Workshop};
use crate::list::Mode;

impl Tab {
    /// Whether what is known of files, and not only their names, decides the order.
    pub fn leans_on_facts(&self) -> bool {
        !matches!(
            self.settings.sort,
            SortKey::Name | SortKey::Modified | SortKey::Created | SortKey::Accessed
        ) || !matches!(self.settings.group, GroupBy::None | GroupBy::Name)
            || !self.wanted.is_empty()
    }

    pub(super) fn is_due(&self) -> bool {
        matches!(self.reading, Reading::Done) || self.built.elapsed() >= PACE.max(self.took * 4)
    }

    /// How long until [`Tab::poll`] has to be called again though nothing wakes it.
    pub fn due_in(&self) -> Option<Duration> {
        let waits = self.stale && self.building.is_none();
        let list = waits.then(|| PACE.max(self.took * 4).saturating_sub(self.built.elapsed()));
        let again = self.late && matches!(self.reading, Reading::Done);
        let again = again.then(|| self.rest());
        let all = list.into_iter().chain(again);
        all.chain(self.stays_for()).min()
    }

    /// Everything the list depends on.
    pub fn ask(&self, rules: &Rules) -> Ask {
        // Until something is found all of it stays listed: names have nothing to say here.
        let all = self.inside.is_some() && self.contents.is_none() && !self.wanted.words.is_empty();
        Ask {
            partial: !matches!(self.reading, Reading::Done),
            shape: self.shape(),
            settings: self.settings.clone(),
            rank: self.rank.clone().filter(|_| self.smart.is_some()),
            filter: if all {
                Arc::default()
            } else {
                Arc::clone(&self.wanted)
            },
            show_hidden: rules.show_hidden,
            show_system: rules.show_system,
            folders_first: rules.folders_first,
            pinned: Arc::clone(&rules.pinned),
            recent: Arc::clone(&rules.recent),
            only: self.limited.clone(),
            without: self.without.clone(),
            contents: self.contents.clone(),
            pick: self.picks(rules.pick.as_ref()),
            closed: Arc::clone(&self.closed),
            facts: Arc::clone(&rules.facts),
            ..Ask::new(self.newest().clone())
        }
    }

    fn shape(&self) -> Shape {
        let smart = self.smart.as_ref().map(|smart| smart.id);
        if self.is_tree() {
            Shape::Tree(Arc::clone(&self.open))
        } else if smart == Some(maia_fs::smart::TIMELINE) {
            Shape::Timeline
        } else if self.flat {
            Shape::Flat
        } else {
            Shape::Folder
        }
    }

    pub(super) fn build(&mut self, rules: &Rules, shop: &Workshop) -> bool {
        self.stale = false;
        self.built = Instant::now();
        self.take_newest();
        let ask = self.ask(rules);
        if self.newest().end() <= AT_ONCE {
            let Some(view) = build(&ask, &Cancel::new()) else {
                return false;
            };
            self.took = self.built.elapsed();
            self.land(view);
            return true;
        }
        let cancel = Cancel::new();
        let (send, answer) = channel();
        let (stop, wake) = (cancel.clone(), shop.wake.clone());
        shop.pool.run_first(move || {
            let start = Instant::now();
            if let Some(view) = build(&ask, &stop)
                && send.send((view, start.elapsed())).is_ok()
            {
                wake.wake();
            }
        });
        self.building = Some(Building { cancel, answer });
        false
    }

    /// The filter's text has changed.
    pub fn filter_changed(&mut self) {
        self.sifts = true;
        self.wanted = Arc::new(maia_fs::query::parse(
            self.filter.text.trim(),
            maia_base::time::now(),
            &people::numbers,
        ));
        if self.filter.text.trim().is_empty() {
            // What was found stays in front among all the others.
            self.choice.go_on_from(self.in_front());
            self.glance = Some(Glance::Ordered);
        } else {
            // Enter opens the first that is found.
            self.choice.start_at_first(true);
        }
        if let Some(inside) = &mut self.inside {
            // The list waits for what is found.
            inside.typed();
        } else {
            self.contents = None;
            self.refresh();
        }
    }

    /// Puts `text` in the filter.
    pub fn set_filter(&mut self, text: &str) {
        self.filter = TextEdit::new(text);
        self.filter_changed();
    }

    /// Empties the filter, and looks for names again if it was for what is in files.
    pub fn drop_filter(&mut self) {
        if self.searches_contents() {
            self.search_contents(false);
        }
        self.set_filter("");
    }

    /// What the filter means.
    pub fn wanted(&self) -> &Filter {
        &self.wanted
    }

    /// Shows the files at any depth, or no longer.
    pub fn set_flat(&mut self, flat: bool, rules: &Rules, shop: &Workshop) {
        if self.flat != flat {
            self.flat = flat;
            self.smart = None;
            self.read(rules, shop);
        }
    }

    /// Lists the files at any depth in place of the folder, or the folder again. That is a step on
    /// the way back, or the one back when it was the last.
    pub fn flip_flat(&mut self, rules: &Rules, shop: &Workshop) {
        let (now, flat) = (self.moment(), !self.flat);
        let returns =
            |last: &Moment| last.path == self.path && last.flat == flat && last.smart.is_none();
        if self.past.behind().next().is_some_and(returns) {
            self.past.back(now, 1);
        } else {
            self.past.leave(now);
        }
        self.set_flat(flat, rules, shop);
    }

    /// Shows items in this size, from rows at 0 to the largest pictures at 1.
    pub fn set_zoom(&mut self, zoom: f32) {
        let was = self.mode();
        self.settings.zoom = zoom.clamp(0.0, 1.0);
        self.settings.column_view = false;
        self.settings.stack_view = false;
        if discriminant(&self.mode()) != discriminant(&was) {
            self.trip.turn();
        }
        if self.mode().is_rows() != was.is_rows() || self.is_tree() || was == Mode::Tree {
            self.refresh();
        }
    }

    /// Works the list out anew. What the keyboard is at stays in sight wherever it goes.
    fn rearrange(&mut self) {
        self.glance = Some(Glance::Ordered);
        self.refresh();
    }

    /// Orders by `key`, or the other way round.
    pub fn sort_by(&mut self, key: SortKey, desc: Option<bool>) {
        match desc {
            Some(desc) => (self.settings.sort, self.settings.desc) = (key, desc),
            None => self.settings.sort_by(key),
        }
        self.rearrange();
    }

    /// Groups by `by`, with every group open.
    pub fn group_by(&mut self, by: GroupBy) {
        self.settings.group = by;
        self.closed = Arc::default();
        self.rearrange();
    }

    /// Folds the group called `label`, or opens it.
    pub fn fold_group(&mut self, label: &str) {
        let closed = Arc::make_mut(&mut self.closed);
        if !closed.remove(label) {
            closed.insert(label.to_owned());
        }
        self.refresh();
    }

    /// Folds every group, or opens them all.
    pub fn fold_groups(&mut self, close: bool) {
        self.closed = if close {
            let labels = self.view.groups.iter().map(|group| group.label.clone());
            Arc::new(labels.collect())
        } else {
            Arc::default()
        };
        self.refresh();
    }

    /// Makes `column` this wide.
    pub fn set_column(&mut self, column: Column, width: f32) {
        match self
            .settings
            .columns
            .iter_mut()
            .find(|(known, _)| *known == column)
        {
            Some((_, wide)) => *wide = width,
            None => self.settings.columns.push((column, width)),
        }
    }

    /// Shows `column`, `width` points wide, or no longer.
    pub fn toggle_column(&mut self, column: Column, width: f32) {
        let columns = &mut self.settings.columns;
        if let Some(at) = columns.iter().position(|(known, _)| *known == column) {
            columns.remove(at);
        } else {
            columns.push((column, width));
        }
    }
}
