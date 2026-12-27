//! Finding things by typing: commands, places, tabs, folders gone to before.

mod arranged;
mod below;
mod commands;
mod jump;
mod letters;
mod places;
mod rank;
mod signs;
mod tabs;

use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::finder::Finder;

pub use rank::{Rank, Typed};
pub use signs::sign;

pub use commands::Commands;
pub use places::Pick;
#[cfg(any(test, feature = "pictures"))]
pub use places::Places;

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Types `words` in Go To.
    pub fn type_place(&mut self, words: &str) {
        self.in_dialog(|finder: &mut Finder<Places>, app| {
            finder.retype(words, app);
            crate::dialog::News::Some
        });
    }

    /// Types `words` in the palette.
    pub fn find_in_palette(&mut self, words: &str) {
        self.in_dialog(|finder: &mut Finder<Commands>, app| {
            finder.retype(words, app);
            crate::dialog::News::Some
        });
    }
}

impl App {
    pub(crate) fn run_palette(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Palette => {
                let palette = Finder::new(Commands::default(), self);
                self.show(palette);
            }
            Command::GoTo => self.go_to(),
            Command::Hints => Self::show_hints(tx),
            Command::TabSearch => {
                let tabs = Finder::new(tabs::Tabs::default(), self);
                self.show(tabs);
            }
            Command::Jump => {
                let folders = Finder::new(jump::Jumps::new(self), self);
                self.show(folders);
            }
            Command::SetMark => self.show_marks(true),
            Command::GoToMark => self.show_marks(false),
            Command::LoadLayout => self.show_layouts(false),
            Command::DeleteLayout => self.show_layouts(true),
            Command::SubfolderMenu => {
                let (id, folder) = (self.panels.active(), self.tab().path.clone());
                if self.tab().is_real() {
                    // The bar of the panel is there however the path is shown, and only once.
                    self.look_below(id, format!("tools/{id}"), &folder, None);
                }
            }
            _ => return false,
        }
        true
    }
}
