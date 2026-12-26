//! Commands for places that are more than a folder.

use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::views::calendar;

impl App {
    pub(super) fn run_places(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            // The program that asks for a file has types of its own.
            Command::TypesFilter if self.picking.is_some() => Self::pick_filters(tx),
            Command::ViewCalendar => calendar::open(self),
            Command::FilterSidebar => self.filter_side(tx),
            Command::ConnectServer => crate::places::ask_server(self),
            _ => return false,
        }
        true
    }

    pub(super) fn on_places(&self, command: Command) -> Option<bool> {
        let page = self.page_ref::<calendar::Days>(self.panels.active());
        (command == Command::ViewCalendar).then_some(page.is_some())
    }
}
