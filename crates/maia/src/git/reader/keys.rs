//! A reader under the keyboard.

use rune::{Key, KeyEvent, Tx};

use super::{AsOf, Line, Reader};
use crate::app::App;
use crate::panels::Id;

/// How far an arrow scrolls what has no lines to go through, as the wheel does.
const ARROW: f32 = 60.0;

/// Scrolls what `viewport` shows by some lines.
pub fn scroll_lines(viewport: String, is_down: bool, tx: &mut Tx) {
    let to = viewport.clone();
    tx.read_scroll_offset(viewport, move |_: &mut App, at, tx| {
        if let Some(at) = at {
            let by = if is_down { ARROW } else { -ARROW };
            tx.scroll_to_y(to, (at.offset[1] + by).clamp(0.0, at.max[1].max(0.0)));
        }
    });
}

impl Reader {
    /// A key while the keyboard is in the reader. False when it was not for it.
    pub fn key_pressed(&mut self, id: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        let viewport = if self.as_of.is_some() {
            AsOf::key(id)
        } else {
            self.key(id)
        };
        let is_list = !self.is_large();
        match &event.key {
            Key::PageUp => tx.scroll_page(viewport, -1),
            Key::PageDown => tx.scroll_page(viewport, 1),
            Key::Home => tx.scroll_to(viewport, 0.0, 0.0),
            Key::End => tx.scroll_to_bottom(viewport),
            Key::Down if is_list => self.step(id, 1, tx),
            Key::Up if is_list => self.step(id, -1, tx),
            Key::Down => scroll_lines(viewport, true, tx),
            Key::Up => scroll_lines(viewport, false, tx),
            Key::Enter if is_list && event.mods.shift => self.show_large(Some(self.at)),
            Key::Enter if is_list => self.toggle(self.at),
            Key::Text(typed) if self.as_of.is_none() => match typed.as_str() {
                " " if is_list => self.toggle(self.at),
                "[" => self.go_by(id, -1, tx),
                "]" => self.go_by(id, 1, tx),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// Goes back by one step: from a file as it was, or a large change. False when there is
    /// nothing to go back from.
    pub fn step_back(&mut self) -> bool {
        if self.as_of.take().is_some() {
            return true;
        }
        let was_large = self.large.is_some();
        if was_large {
            self.show_large(None);
        }
        was_large
    }

    /// Moves the keyboard to another file.
    fn step(&mut self, id: Id, by: isize, tx: &mut Tx) {
        match self.neighbour(by) {
            Some(file) => {
                self.at = file;
                self.version += 1;
                self.reveal(id, tx);
            }
            // Above the first file is what the commit says.
            None if by < 0 => tx.scroll_to(self.key(id), 0.0, 0.0),
            None => tx.scroll_page(self.key(id), 1),
        }
    }

    /// Opens the change of the next file, or of the one before.
    fn go_by(&mut self, id: Id, by: isize, tx: &mut Tx) {
        let to = if self.is_open(self.at) || self.large.is_some() {
            self.neighbour(by)
        } else {
            Some(self.at)
        };
        let Some(to) = to else { return };
        if self.large.is_some() {
            return self.show_large(Some(to));
        }
        self.open.retain(|open| open.file == to);
        self.at = to;
        self.unfold(to);
        self.lay();
        self.reveal(id, tx);
    }

    fn reveal(&self, id: Id, tx: &mut Tx) {
        let is_shown = |line: &Line| matches!(line, Line::File(at, _) if *at == self.at);
        if self.lines.iter().any(is_shown) {
            tx.scroll_into_view_in(self.key(id), format!("file/{}", self.at));
        }
    }
}
