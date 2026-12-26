//! Windows, layouts, and Maia itself: installing it, keeping it up to date, getting to know it.

mod layouts;
mod open;

use maia_config::Command;
use rune::Tx;

use crate::app::App;

impl App {
    pub(crate) fn run_window(&mut self, command: Command, tx: &mut Tx) -> bool {
        self.run_windows(command) || self.run_layouts(command, tx)
    }
}
