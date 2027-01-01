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
use maia_ui::icons;
use rune::Tx;

use crate::app::App;
use crate::chrome::TINY;
use crate::list;
use crate::panels::Id;
use crate::popup::{Hook, Lines};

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
        let panel = self.panels.now();
        let (laid, under) = (
            list::lay(tab, &self.look, panel.room),
            panel.under(&self.look),
        );
        let keys = [list::key(tab), list::item_key(tab, id)];
        list::glance::bring(tx, keys, (tab, &laid), id, (panel.room[1], under));
        Hook::Item(list::item_key(tab, id))
    }

    /// Under the button for ways to show things, or under that of the menu where a narrow bar or
    /// a page has only that.
    pub(crate) fn under_bar(&self) -> Hook {
        let panel = self.panels.now();
        let has_view = if self.look.is_mac() {
            panel.shows_views.get()
        } else {
            !panel.tab().hides_list() && panel.room[0] >= TINY
        };
        let button = if has_view { "view" } else { "more" };
        Hook::Under(format!("{}/{button}", panel.id))
    }

    pub(crate) fn run_menus(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::ContextMenu => {
                let tab = self.tab();
                // All can be chosen with the cursor nowhere, or on something that is not.
                let cursor = tab.choice.cursor.filter(|id| tab.is_meant(*id));
                let on = cursor.or_else(|| tab.first_meant(1).0.first().copied());
                self.menu_at(on.filter(|_| tab.shows_choice()), tx);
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

    /// The menu of what can be made in the folder of the panel `id`, under its button in the
    /// command bar.
    pub fn new_menu(&mut self, id: Id, tx: &mut Tx) {
        self.panels.focus(id);
        let mut lines = Lines::new();
        lines.offer_all(self, &[Command::NewFolder, Command::NewFile]);
        self.open_menu(lines, Some(Hook::Under(format!("{id}/new"))), tx);
    }

    /// The menu of the order of its list, under the button beside that.
    pub fn sort_menu(&mut self, id: Id, tx: &mut Tx) {
        self.panels.focus(id);
        let mut lines = self.orders();
        lines
            .rule()
            .more("Group By", Some(&icons::GROUP), self.groups());
        self.open_menu(lines, Some(Hook::Under(format!("{id}/sort"))), tx);
    }

    /// The menu of ways to show the folder of the panel `id`, under its button.
    pub fn view_menu(&mut self, id: Id, tx: &mut Tx) {
        self.panels.focus(id);
        let lines = self.view_lines();
        self.open_menu(lines, Some(self.under_bar()), tx);
    }
}
