//! The commands that open the page, and the ways through it.

use std::path::Path;

use maia_git::compare::Order;
use rune::Tx;

use super::{GitPage, Part, history_mut, page_mut};
use crate::app::App;
use crate::dialog::News;
use crate::panels::Id;

impl App {
    /// The page of the repository that the tab in front is in, turned to `part`.
    fn git_page(&mut self, part: Part) -> Option<&mut GitPage> {
        let id = self.panels.active();
        if page_mut(self, id).is_none() {
            let Some(status) = self.tab().status().cloned() else {
                self.not_in_a_repository();
                return None;
            };
            let mut page = GitPage::new(self, &status, id);
            page.turn_to(self, part);
            self.open_page(page);
        } else {
            self.with_git_page(id, |page, app| page.turn_to(app, part));
        }
        page_mut(self, id)
    }

    /// Lends the page of the panel `id` to `with`.
    fn with_git_page(&mut self, id: Id, with: impl FnOnce(&mut GitPage, &mut Self)) {
        self.in_page(id, |page, app| {
            with(page, app);
            News::Some
        });
    }

    /// Opens a part of the page, or closes the page when that part is shown.
    pub(in crate::git) fn toggle_git_page(&mut self, part: Part) {
        let id = self.panels.active();
        if page_mut(self, id).is_some_and(|page| page.part == part) {
            self.close_page();
        } else {
            self.git_page(part);
        }
    }

    /// Whether a part of the page is what the tab in front shows.
    pub(in crate::git) fn shows_git_page(&self, part: Part) -> bool {
        super::page_of(self, self.panels.active()).is_some_and(|page| page.part == part)
    }

    pub(super) fn turn_git_page(&mut self, id: Id, part: Part, _: &mut Tx) {
        self.panels.focus(id);
        self.with_git_page(id, |page, app| page.turn_to(app, part));
    }

    /// Shows what is not committed.
    pub(in crate::git) fn show_changes(&mut self, id: Id, tx: &mut Tx) {
        self.turn_git_page(id, Part::Changes, tx);
    }

    /// Opens the page at the changes, where conflicts are settled.
    pub(in crate::git) fn open_changes(&mut self) {
        self.git_page(Part::Changes);
    }

    /// Opens the search of the history.
    pub(in crate::git) fn search_history(&mut self, tx: &mut Tx) {
        if self.git_page(Part::History).is_some() {
            self.look_in_history(self.panels.active(), tx);
        }
    }

    pub(super) fn look_in_history(&mut self, id: Id, tx: &mut Tx) {
        let folder = self.tab_of(id).map(|tab| tab.path.clone());
        let Some((page, folder)) = page_mut(self, id).zip(folder) else {
            return;
        };
        let within = page.repository.relative(&folder).unwrap_or(&folder);
        if let Some(history) = &mut page.history {
            history.open_search(within, id, tx);
        }
    }

    /// Searches the history when its page has the keyboard. False when a list has it.
    pub(crate) fn filters_history(&mut self, tx: &mut Tx) -> bool {
        if self.lists_keys() {
            return false;
        }
        if page_mut(self, self.panels.active()).is_some() {
            self.search_history(tx);
        }
        true
    }

    /// Reads the page in front anew, when there is one.
    pub(crate) fn refresh_git_page(&mut self) {
        self.refresh_if_github();
        let id = self.panels.active();
        if let Some(page) = page_mut(self, id) {
            page.refresh();
        }
    }

    /// Shows the commits that changed the file at `path`.
    pub(in crate::git) fn show_file_history(&mut self, path: &Path) {
        let Some(page) = self.git_page(Part::History) else {
            return;
        };
        let path = match page.repository.relative(path) {
            Some(path) => path.to_owned(),
            None => return self.notices.complain("This file is not in the repository"),
        };
        if let Some(history) = &mut page.history {
            history.show_file(&path);
        }
    }

    /// Compares two branches or commits, the old one first.
    pub(in crate::git) fn compare_in_history(&mut self, old: &str, new: &str) {
        if let Some(page) = self.git_page(Part::History)
            && let Some(history) = &mut page.history
        {
            history.compare(old, new, Order::AsNamed);
        }
    }

    /// Opens the history of the tab in front at a commit.
    pub(crate) fn show_commit(&mut self, hash: &str, tx: &mut Tx) {
        if self.git_page(Part::History).is_some() {
            let id = self.panels.active();
            self.go_to_commit(id, hash, tx);
        }
    }

    /// Goes to a commit in the history of the panel `id`.
    pub(in crate::git) fn go_to_commit(&mut self, id: Id, hash: &str, tx: &mut Tx) {
        if let Some(history) = history_mut(self, id) {
            history.go_to(hash);
            history.show_row(id, tx);
        }
    }

    /// Goes to the commit above or below the one that is open.
    pub(in crate::git) fn step_commit(&mut self, id: Id, by: isize, tx: &mut Tx) {
        let is_wide = super::is_wide(self, id);
        if let Some(history) = history_mut(self, id) {
            let was_inside = std::mem::replace(&mut history.is_inside, true);
            history.step(by);
            history.is_inside = was_inside || !is_wide;
            history.show_row(id, tx);
        }
    }

    /// Goes back by one step from what is beside the history.
    pub(in crate::git) fn reader_back(&mut self, id: Id, _: &mut Tx) {
        if let Some(history) = history_mut(self, id) {
            history.leave_reader();
        }
    }
}
