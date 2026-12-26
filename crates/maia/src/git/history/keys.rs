//! The history under the keyboard.

use rune::{Key, KeyEvent, Tx};

use super::History;
use crate::panels::Id;

/// What a key asks of the page that the history is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// It was not for the history.
    Nothing,
    /// It is done.
    Done,
    /// To show what is not committed.
    Changes,
    /// The menu of the commit in this row.
    Menu(usize),
    /// The menu of this file of what is read.
    FileMenu(usize),
}

impl History {
    /// A key while the panel has the keyboard. `is_wide` says that the reader is beside the list.
    pub fn key_pressed(&mut self, id: Id, event: &KeyEvent, is_wide: bool, tx: &mut Tx) -> Asked {
        let is_menu =
            event.key == Key::ContextMenu || event.key == Key::Function(10) && event.mods.shift;
        if self.typed.is_some() && tx.text_focused() {
            return self.key_in_search(event, is_wide, tx);
        }
        if self.is_inside {
            if event.key == Key::Left && is_wide && !self.is_comparing() {
                self.is_inside = false;
                return Asked::Done;
            }
            if let Some(reader) = self.reader.as_ref().filter(|it| is_menu && !it.is_large()) {
                return Asked::FileMenu(reader.at());
            }
            let reader = self.reader.as_mut();
            if reader.is_some_and(|reader| reader.key_pressed(id, event, tx)) {
                return Asked::Done;
            }
            return Asked::Nothing;
        }
        let page = self.page as isize;
        match event.key {
            Key::Function(3) if self.typed.is_some() => {
                self.step(if event.mods.shift { -1 } else { 1 });
            }
            Key::Up => self.step(-1),
            Key::Down => self.step(1),
            Key::PageUp => self.step(-page),
            Key::PageDown => self.step(page),
            Key::Home => self.step(isize::MIN),
            Key::End => {
                // As far as was read; more is asked for and End goes on from there.
                self.browser.log().want(self.browser.log().len() + 1_000);
                self.step(isize::MAX);
            }
            Key::Enter | Key::Right if self.is_changes(self.at) => return Asked::Changes,
            Key::Enter | Key::Right => {
                self.open_reader();
                self.is_inside = self.reader.is_some();
            }
            _ if is_menu => return Asked::Menu(self.at),
            _ => return Asked::Nothing,
        }
        self.show_row(id, tx);
        Asked::Done
    }

    /// Up and down go among what was found while one types.
    fn key_in_search(&mut self, event: &KeyEvent, is_wide: bool, tx: &mut Tx) -> Asked {
        match event.key {
            Key::Enter | Key::Function(3) => self.step(if event.mods.shift { -1 } else { 1 }),
            Key::Down => {
                tx.blur();
                if is_wide {
                    self.open_reader();
                }
            }
            Key::Escape => {
                self.close_search();
                tx.blur();
            }
            _ => return Asked::Nothing,
        }
        Asked::Done
    }
}
