//! Commands: what each does, whether it can be done now, and whether it is on.
//!
//! Every command is in one of the modules here, by what it is about. Each of them answers for its
//! own and passes on the rest, so that a command that nobody does is found by a test.

mod files;
mod go;
mod inspect;
mod look;
mod panes;
mod places;

use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::panels::Id;
use crate::repeat::repeats;
use crate::tab::Tab;

impl App {
    /// Does `command`, once for each press of its keys unless it is one that goes on.
    pub fn run(&mut self, command: Command, tx: &mut Tx) {
        if tx.key_repeat() && !repeats(command) {
            return;
        }
        self.over.popup_at = self.over.popup.take().map(|popup| popup.hook);
        if self.run_in_archive(command, tx) || self.may(command) == Some(false) {
            if let Some(why) = self.why_not_find(command) {
                self.notices.say(why);
            }
            return;
        }
        self.hand_out(command, tx);
    }

    /// Gives `command` to the part of the window that does it. False when there is none.
    pub fn hand_out(&mut self, command: Command, tx: &mut Tx) -> bool {
        self.run_places(command, tx)
            || self.run_go(command, tx)
            || self.run_panes(command, tx)
            || self.run_look(command, tx)
            || self.run_inspect(command, tx)
            || self.run_find(command, tx)
            || self.run_git(command, tx)
            || self.run_files(command, tx)
            || self.run_terminal(command, tx)
            || self.run_menus(command, tx)
            || self.run_palette(command, tx)
            || self.run_window(command, tx)
            || self.run_options(command, tx)
            || self.run_setup(command, tx)
            || self.run_welcome(command, tx)
            || self.run_more_files(command, tx)
    }

    /// Whether `command` has something to do now. Menus show the others faint.
    pub fn can(&self, command: Command) -> bool {
        self.may(command).unwrap_or_else(|| self.fits(command))
    }

    /// Whether `command` can be done at all. `None` for one that is run all the same when it does not
    /// fit what is chosen: it then says what to choose, which a key without an effect would not.
    fn may(&self, command: Command) -> Option<bool> {
        if !command.is_here() {
            return Some(false);
        }
        if let Some(can) = self.can_terminal(command) {
            return Some(can);
        }
        if let Some(can) = self.can_find(command) {
            return Some(can);
        }
        let tab = self.tab();
        Some(match command {
            Command::Back | Command::Forward | Command::Up => {
                self.leads(self.panels.active(), command).is_some()
            }
            Command::ReopenTab => !self.closed.is_empty(),
            Command::CloseOtherTabs | Command::NextTab | Command::PrevTab => {
                self.panels.now().tabs().len() > 1
            }
            Command::CloseRightTabs => {
                self.panels.now().front() + 1 < self.panels.now().tabs().len()
            }
            Command::CloseLeftTabs => self.panels.now().front() > 0,
            Command::FocusNextPanel | Command::FocusPrevPanel => self.stops().len() > 1,
            Command::WidenPage => self.can_widen(self.panels.active()),
            Command::ClosePanel => self.panels.count() > 1,
            Command::GroupExpandAll => tab.view.groups.iter().any(|group| group.closed),
            Command::GroupCollapseAll => {
                tab.is_tree() && !tab.open.is_empty()
                    || tab.view.groups.iter().any(|group| !group.closed)
            }
            Command::NewFolder | Command::NewFile | Command::Paste => takes(tab, command),
            Command::Copy
            | Command::Cut
            | Command::Trash
            | Command::DeletePermanent
            | Command::Duplicate
            | Command::Rename => return (!gives(tab, command)).then_some(false),
            Command::Activate => self.has_targets() || tab.first().is_some(),
            Command::ToggleBookmark => !self.to_bookmark().is_empty(),
            _ => return self.can_inspect(command),
        })
    }

    /// Whether `command`, one for the files of a list or for what is chosen among them, can be done
    /// in the panel `id`. [`App::can`] is about the panel with the keyboard, which others get when
    /// a button in them is pressed.
    pub fn can_in(&self, id: Id, command: Command) -> bool {
        let Some(tab) = self.tab_of(id).filter(|_| command.is_here()) else {
            return false;
        };
        match command {
            Command::NewFolder | Command::NewFile | Command::Paste => takes(tab, command),
            Command::RestoreTrash | Command::EmptyTrash => self.fits_files(command, tab),
            _ => gives(tab, command) && self.fits_files(command, tab),
        }
    }

    /// Whether what `command` turns on is on; `None` for one that turns nothing on.
    pub fn is_on(&self, command: Command) -> Option<bool> {
        if command == Command::ToggleBookmark {
            return Some(self.is_bookmarked(&self.to_bookmark()));
        }
        if command == Command::ComparePanels {
            return Some(self.compares_panels());
        }
        self.on_look(command)
            .or_else(|| self.on_panes(command))
            .or_else(|| self.on_inspect(command))
            .or_else(|| self.on_find(command))
            .or_else(|| self.on_git(command))
            .or_else(|| self.on_terminal(command))
            .or_else(|| self.on_places(command))
    }

    /// Whether anything is chosen, or the keyboard is at something, where it can be seen.
    pub fn has_targets(&self) -> bool {
        self.tab().has_targets()
    }
}

/// Whether what `command` makes or brings can be in the folder of `tab`, and would be seen there.
fn takes(tab: &Tab, command: Command) -> bool {
    let is_place = if command == Command::Paste {
        tab.is_real()
    } else {
        tab.is_real() && tab.smart.is_none()
    };
    tab.shows_choice() && (tab.archive.is_some() || is_place)
}

/// Whether things that `tab` lists can be given to `command` at all, whatever is chosen.
fn gives(tab: &Tab, command: Command) -> bool {
    let goes = matches!(command, Command::Trash | Command::DeletePermanent);
    let is_place = tab.is_real() || tab.archive.is_some() || tab.is_gathered && goes;
    is_place && tab.shows_choice()
}
