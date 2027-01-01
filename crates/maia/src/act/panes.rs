//! Commands for tabs and panels.

use std::path::PathBuf;

use maia_config::Command;
use maia_config::settings::{NewTabShows, Startup};
use rune::Tx;

use crate::app::App;
use crate::panel::Panel;
use crate::panels::{Edge, Id};
use crate::place;
use crate::tab::{Moment, Tab};

impl App {
    pub(super) fn run_panes(&mut self, command: Command, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        let front = self.panels.now().front();
        match command {
            Command::NewTab => {
                let to = self.new_tab_place(self.tab().path.clone());
                self.new_tab(id, Moment::new(to), true);
            }
            Command::DuplicateTab => {
                let now = self.tab().moment();
                self.new_tab(id, now, true);
            }
            Command::CloseTab => {
                let tab = self.tab().id;
                self.shut_tab(id, tab);
            }
            Command::CloseOtherTabs => self.shut_tabs(|at, tab| at != front && !tab.pinned),
            Command::CloseRightTabs => self.shut_tabs(|at, tab| at > front && !tab.pinned),
            Command::CloseLeftTabs => self.shut_tabs(|at, tab| at < front && !tab.pinned),
            Command::CloseAllTabs => self.close_all_tabs(),
            Command::ReopenTab => {
                self.reopen(self.closed.len().saturating_sub(1));
            }
            Command::PinTab => self.panels.now_mut().pin(front),
            Command::NextTab => self.turn(1),
            Command::PrevTab => self.turn(-1),
            Command::MoveTabLeft => self.panels.now_mut().shift(front, front.saturating_sub(1)),
            Command::MoveTabRight => self.panels.now_mut().shift(front, front + 1),
            Command::LastTab => self.nth(self.panels.now().tabs().len() - 1),
            Command::SplitRight | Command::SplitBottom => {
                let right = command == Command::SplitRight;
                let now = self.tab().moment();
                self.split(id, now, if right { Edge::Right } else { Edge::Bottom });
            }
            Command::ClosePanel => {
                self.close_panel(id);
                self.rewatch();
            }
            Command::FocusNextPanel => self.focus_next(1),
            Command::FocusPrevPanel => self.focus_next(-1),
            Command::ToggleSidebar => {
                self.sidebar.open = !self.sidebar.open;
            }
            Command::ToggleInspector => self.toggle_inspector(),
            Command::WidenPage => self.pages.fills = !self.pages.fills,
            Command::Quit => tx.request_quit(),
            _ => match tab_of_command(command) {
                Some(at) => self.nth(at),
                None => return false,
            },
        }
        true
    }

    /// Where a new tab opens beside one that shows `now`.
    fn new_tab_place(&self, now: PathBuf) -> PathBuf {
        match &self.settings.new_tab {
            NewTabShows::Current => now,
            NewTabShows::Home => self.engines.around.folders.home.clone(),
            NewTabShows::Computer => place::COMPUTER.into(),
            NewTabShows::Custom(path) => path.clone(),
        }
    }

    /// Pinned ones stay, unless they are all there is.
    fn close_all_tabs(&mut self) {
        let all = self.panels.now().tabs().iter().all(|tab| tab.pinned);
        self.shut_tabs(|_, tab| all || !tab.pinned);
    }

    /// Closes the tabs of the panel in use that `which` picks by their places.
    fn shut_tabs(&mut self, which: impl Fn(usize, &Tab) -> bool) {
        let id = self.panels.active();
        let tabs = self.panels.now().tabs().iter().enumerate();
        let picked = tabs.filter(|(at, tab)| which(*at, tab));
        let picked: Vec<usize> = picked.map(|(at, _)| at).collect();
        // From the last, so that the places of the others stay.
        for at in picked.into_iter().rev() {
            self.close_tab(id, at);
        }
    }

    fn toggle_inspector(&mut self) {
        // A page beside the list has its place, and gives it up.
        let was_page = self.tab().has_page_aside() && self.close_page();
        let panel = self.panels.now_mut();
        panel.inspector = was_page || !panel.inspector;
        // Where there is no room for both, it stood in place of the list.
        panel.tab_mut().come_back();
    }

    pub(super) fn on_panes(&self, command: Command) -> Option<bool> {
        Some(match command {
            Command::PinTab => self.tab().pinned,
            Command::ToggleSidebar => self.sidebar.open,
            Command::ToggleInspector => self.panels.now().inspector && !self.tab().has_page_aside(),
            Command::WidenPage => self.pages.fills,
            _ => return None,
        })
    }

    /// Where a window begins that has nothing to go on with.
    pub fn startup_place(&self) -> PathBuf {
        match &self.settings.startup {
            Startup::Computer => place::COMPUTER.into(),
            Startup::Custom(path) => path.clone(),
            _ => self.engines.around.folders.home.clone(),
        }
    }

    /// What a window shows once its last tab was closed: what a new tab does, and where that is the
    /// folder of the tab before, what a first window does.
    pub fn first_place(&self) -> PathBuf {
        self.new_tab_place(self.startup_place())
    }

    /// Closes a panel. Its tabs can be opened again.
    pub fn close_panel(&mut self, id: Id) {
        if let Some(panel) = self.panels.close(id) {
            self.note_closed(panel.into_tabs());
        }
    }

    /// Closes the tab with the number `tab`.
    pub fn shut_tab(&mut self, panel: Id, tab: u64) {
        let at = self
            .panels
            .get(panel)
            .and_then(|panel| place_of(panel, tab));
        if let Some(at) = at {
            self.close_tab(panel, at);
        }
    }

    /// Brings the tab with the number `tab` to the front.
    pub fn show_tab(&mut self, panel: Id, tab: u64, tx: &mut Tx) {
        let Some(known) = self.panels.get_mut(panel) else {
            return;
        };
        if let Some(at) = place_of(known, tab) {
            known.show(at);
            tx.blur();
            self.shown(panel);
        }
    }

    fn nth(&mut self, at: usize) {
        self.panels.now_mut().show(at);
        self.shown(self.panels.active());
    }

    /// Opens the closed tab at `at` again, in the panel in use.
    pub fn reopen(&mut self, at: usize) {
        if at < self.closed.len() {
            let tab = self.closed.remove(at);
            self.panels.now_mut().insert(tab, None, true);
            self.shown(self.panels.active());
        }
    }

    fn turn(&mut self, by: isize) {
        self.panels.now_mut().turn(by);
        self.shown(self.panels.active());
    }

    /// Another tab is in front now.
    fn shown(&mut self, panel: Id) {
        if let Some(tab) = self.tab_of_mut(panel) {
            tab.come_back();
        }
        self.rewatch();
    }

    /// Every list, and every page beside one, from the left: each can have the keyboard.
    pub(super) fn stops(&self) -> Vec<(Id, bool)> {
        let ids = self.panels.tree.leaves().into_iter();
        ids.flat_map(|id| {
            let page = self.tab_of(id).is_some_and(Tab::has_page_aside);
            [Some((id, false)), page.then_some((id, true))]
        })
        .flatten()
        .collect()
    }

    fn focus_next(&mut self, by: isize) {
        let stops = self.stops();
        let tab = self.tab();
        let now = (
            self.panels.active(),
            tab.has_page_aside() && tab.page_has_keys(),
        );
        let Some(at) = stops.iter().position(|stop| *stop == now) else {
            return;
        };
        let next = (at.cast_signed() + by).rem_euclid(stops.len().cast_signed());
        if let Some((id, to_page)) = stops.get(next.cast_unsigned()) {
            self.panels.focus(*id);
            self.give_page_keys(*id, *to_page);
        }
    }
}

fn place_of(panel: &Panel, tab: u64) -> Option<usize> {
    panel.tabs().iter().position(|known| known.id == tab)
}

/// The place of the tab that `command` brings to the front.
fn tab_of_command(command: Command) -> Option<usize> {
    const PLACES: [Command; 8] = [
        Command::Tab1,
        Command::Tab2,
        Command::Tab3,
        Command::Tab4,
        Command::Tab5,
        Command::Tab6,
        Command::Tab7,
        Command::Tab8,
    ];
    PLACES.iter().position(|known| *known == command)
}
