//! The changes under the keyboard.

use maia_git::work::List;
use rune::{Key, KeyEvent, Tx};

use super::deeds::Deed;
use super::{Changes, Line, list, message};
use crate::app::App;
use crate::git::reader::scroll_lines;
use crate::keys;
use crate::panels::Id;
use crate::popup::Hook;

/// Rows the keyboard goes by with a page.
const PAGE: isize = 12;

impl Changes {
    /// Moves the keyboard by some files. False when there is none further.
    pub(super) fn step(&mut self, id: Id, by: isize, tx: &mut Tx) -> bool {
        let Some(row) = self.neighbour(by) else {
            return false;
        };
        self.go_to(row);
        tx.scroll_into_view_in(list::key(id), row.to_string());
        // The first file shows the name of its list too.
        if self.neighbour(-1).is_none() {
            tx.scroll_into_view_in(list::key(id), "0");
        }
        true
    }

    /// The row of the file `by` files after the one the keyboard is at, or of the last on the
    /// way there. None when there is none.
    pub(super) fn neighbour(&self, by: isize) -> Option<usize> {
        let files: Vec<usize> = (0..self.lines.len())
            .filter(|&row| matches!(self.lines.get(row), Some(Line::File(..))))
            .collect();
        let row = self.row_at()?;
        let now = files.iter().position(|&it| it == row)?;
        let to = now
            .saturating_add_signed(by)
            .min(files.len().saturating_sub(1));
        files.get(to).copied().filter(|_| to != now)
    }

    /// Puts the keyboard at the file in the row `row`.
    pub(super) fn go_to(&mut self, row: usize) {
        if let Some(Line::File(list, at)) = self.lines.get(row).copied()
            && let Some(file) = self.file(list, at)
        {
            let path = file.path.clone();
            self.open(Some((list, path)));
        }
    }

    /// The place of the chosen file in its list.
    fn place(&self) -> Option<(List, usize)> {
        match self.lines.get(self.row_at()?)? {
            Line::File(list, at) => Some((*list, *at)),
            Line::Head(_) => None,
        }
    }

    fn move_chosen(&self) -> Option<Deed> {
        self.place().map(|(list, at)| Deed::Move(list, at))
    }

    /// A key while the panel has the keyboard. What it wants done is given back: `Ok` with
    /// nothing when it is done, `Err` when it was not for the page.
    pub(super) fn key_pressed(
        &mut self,
        id: Id,
        event: &KeyEvent,
        tx: &mut Tx,
    ) -> Result<Option<Deed>, ()> {
        if event.key == Key::Enter && event.mods.cmd {
            if self.page.draft.summary.trim().is_empty() && !self.is_in_conflict() {
                tx.focus_when_shown(message::summary_key(id), false);
            }
            return Ok(Some(Deed::Commit));
        }
        if tx.text_focused() {
            return match event.key {
                Key::Escape => {
                    tx.blur();
                    Ok(None)
                }
                _ => Err(()),
            };
        }
        // Space is for the file from here on, not for a button of the message.
        tx.blur();
        if self.is_inside {
            self.key_inside(id, event, tx)
        } else {
            self.key_in_list(id, event, tx)
        }
    }

    /// A key while the keyboard goes through the change of the file that is open.
    fn key_inside(&mut self, id: Id, event: &KeyEvent, tx: &mut Tx) -> Result<Option<Deed>, ()> {
        let viewport = self.change_key(id);
        match &event.key {
            Key::Up | Key::Down => {
                let is_down = event.key == Key::Down;
                if !self.step_line(id, is_down, event.mods.shift, tx) {
                    scroll_lines(viewport, is_down, tx);
                }
            }
            Key::PageUp => tx.scroll_page(viewport, -1),
            Key::PageDown => tx.scroll_page(viewport, 1),
            Key::Home => tx.scroll_to(viewport, 0.0, 0.0),
            Key::End => tx.scroll_to_bottom(viewport),
            Key::Left => self.is_inside = false,
            Key::Text(typed) if typed == "[" => drop(self.step(id, -1, tx)),
            Key::Text(typed) if typed == "]" => drop(self.step(id, 1, tx)),
            Key::Text(typed) if typed == " " && self.line.is_some() => self.pick_line(),
            Key::Text(typed) if typed == " " => return Ok(self.move_chosen()),
            Key::Enter => return Ok(self.hunk_at().map(Deed::MoveHunk)),
            _ => return Err(()),
        }
        Ok(None)
    }

    /// A key while it goes through the files.
    fn key_in_list(&mut self, id: Id, event: &KeyEvent, tx: &mut Tx) -> Result<Option<Deed>, ()> {
        match &event.key {
            Key::Up => {
                if !self.step(id, -1, tx) && !self.is_in_conflict() {
                    tx.focus_when_shown(message::summary_key(id), false);
                }
            }
            Key::Down => drop(self.step(id, 1, tx)),
            Key::PageUp => drop(self.step(id, -PAGE, tx)),
            Key::PageDown => drop(self.step(id, PAGE, tx)),
            Key::Home => drop(self.step(id, isize::MIN, tx)),
            Key::End => drop(self.step(id, isize::MAX, tx)),
            Key::Enter | Key::Right => self.is_inside = self.at.is_some(),
            Key::Text(typed) if typed == " " => return Ok(self.move_chosen()),
            Key::Delete => {
                return match self.place() {
                    Some((List::Unstaged, at)) => Ok(Some(Deed::Discard(at))),
                    _ => Ok(None),
                };
            }
            _ => return Err(()),
        }
        Ok(None)
    }
}

impl App {
    /// Gives a key to the changes, which are lent out of the page meanwhile. False when it was
    /// not for them.
    pub(in crate::git) fn changes_key(
        &mut self,
        changes: &mut Changes,
        id: Id,
        event: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        if keys::asks_for_menu(event) && !tx.text_focused() {
            if let Some((list, at)) = changes.place() {
                let lines = changes.file_lines(id, list, at);
                let place = usize::from(list == List::Unstaged);
                let under = Hook::Item(format!("git/{id}/changed/{place}/{at}"));
                self.open_menu(lines, Some(under), tx);
            }
            return true;
        }
        // Letters are for the message, wherever the keyboard is.
        if let Key::Text(letter) = &event.key
            && !tx.text_focused()
            && !changes.is_in_conflict()
            && keys::types(event.mods)
            && letter.chars().all(char::is_alphanumeric)
        {
            changes.summary.insert(letter);
            self.git
                .keep_draft(changes.repository.root().to_owned(), changes.typed());
            tx.focus_when_shown(message::summary_key(id), false);
            return true;
        }
        match changes.key_pressed(id, event, tx) {
            Ok(deed) => {
                if let Some(deed) = deed {
                    self.do_wanted(changes.wanted(deed));
                }
                true
            }
            Err(()) => false,
        }
    }
}
