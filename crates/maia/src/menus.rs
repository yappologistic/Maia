//! The menus of the window: what each of them offers, and when.

mod chosen;
mod fits;
mod folder;
mod item;
mod own;
mod place;
mod tags;
mod window;

use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::chrome::TINY;
use crate::list;
use crate::panels::Id;
use crate::popup::Hook;

pub use chosen::{Chosen, Where};

impl App {
    /// The menu of the item `on` and all that is chosen, or of the folder itself.
    pub fn menu_at(&mut self, on: Option<u32>, tx: &mut Tx) {
        self.engines.learn_programs();
        let hook = self
            .input
            .pointed
            .is_none()
            .then(|| self.menu_place(on, tx));
        let lines = match on {
            Some(_) => self.item_lines(),
            None => self.folder_lines(),
        };
        self.open_menu(lines, hook, tx);
    }

    /// Where the menu of an item hangs when no pointer asked for it.
    fn menu_place(&self, on: Option<u32>, tx: &mut Tx) -> Hook {
        let tab = self.tab();
        let Some(id) = on else {
            return self.under_bar();
        };
        let key = list::item_key(self.panels.active(), tab, id);
        tx.scroll_into_view_in(list::key(tab), key.clone());
        Hook::Item(key)
    }

    /// Under the button for ways to show things, or under that of the menu where a narrow bar or
    /// a page has only that.
    pub(crate) fn under_bar(&self) -> Hook {
        let panel = self.panels.now();
        let has_view = !panel.tab().hides_list() && panel.room[0] >= TINY;
        let button = if has_view { "view" } else { "more" };
        Hook::Under(format!("{}/{button}", panel.id))
    }

    pub(crate) fn run_menus(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::ContextMenu => {
                let tab = self.tab();
                let chosen = if tab.shows_choice() {
                    tab.choice.targets(&tab.view)
                } else {
                    Vec::new()
                };
                // All can be chosen with the cursor nowhere, or on something that is not.
                let cursor = tab.choice.cursor.filter(|id| chosen.contains(id));
                self.menu_at(cursor.or(chosen.first().copied()), tx);
            }
            Command::MainMenu => {
                let lines = self.main_lines();
                let hook = Hook::Under(format!("{}/more", self.panels.active()));
                self.open_menu(lines, Some(hook), tx);
            }
            Command::QuickMenu => {
                let lines = self.quick_lines();
                self.open_menu(lines, None, tx);
            }
            _ => return false,
        }
        true
    }

    /// The menu of ways to show the folder of the panel `id`, under its button.
    pub fn view_menu(&mut self, id: Id, tx: &mut Tx) {
        self.panels.focus(id);
        let lines = self.view_lines();
        self.open_menu(lines, Some(self.under_bar()), tx);
    }
}
