//! Keys pressed after an editor was asked for and before it is there: they are for its text. The
//! list would take a letter for its filter, and Delete for the file.

use rune::{Key, KeyEvent, Tx};

use super::Editing;
use crate::app::App;
use crate::inspect::turn::Wish;
use crate::panels::Id;

/// More than anybody types meanwhile.
const MOST: usize = 256;

/// The keys, for the editor in this panel.
pub struct Held {
    panel: Id,
    keys: Vec<KeyEvent>,
}

impl App {
    /// From now on keys are for the editor that opens in the panel `id`.
    pub(super) fn hold_keys(&mut self, id: Id) {
        self.inspect.held = Some(Held {
            panel: id,
            keys: Vec::new(),
        });
    }

    /// They are for whatever has the keyboard again.
    pub(crate) fn hold_no_keys(&mut self) {
        self.inspect.held = None;
    }

    /// Keeps a key for the editor that opens. Escape gives the wait up when nothing was typed, and
    /// so does a second one, as a disk may never answer.
    pub(crate) fn holds_key(&mut self, event: &KeyEvent) -> bool {
        let Some(held) = &mut self.inspect.held else {
            return false;
        };
        let is_last = held.keys.last().is_none_or(|key| key.key == Key::Escape);
        if event.key == Key::Escape && is_last {
            self.no_editor();
        } else if held.keys.len() < MOST {
            held.keys.push(event.clone());
        }
        true
    }

    /// The editor that is on its way is not wanted any more.
    fn no_editor(&mut self) {
        self.inspect.opening = None;
        if let Some(held) = self.inspect.held.take()
            && let Some(inspector) = self.inspect.open.get_mut(&held.panel)
        {
            inspector.wish = None;
        }
    }

    /// Gives the keys to the editor once it has the keyboard, or forgets them when none opened.
    pub(crate) fn poll_held(&mut self, tx: &mut Tx) -> bool {
        let Some(id) = self.inspect.held.as_ref().map(|held| held.panel) else {
            return false;
        };
        let inspector = self.inspect.open.get(&id);
        let is_wished = inspector.is_some_and(|it| matches!(it.wish, Some(Wish::Edit)));
        let opens = is_wished || self.inspect.opening.is_some();
        if opens && self.panels.active() == id {
            return false;
        }
        if self.panels.active() != id || self.inspect.show_as::<Editing>(id).is_none() {
            self.inspect.held = None;
            return true;
        }
        if tx.focused() != Some("input") {
            return false;
        }
        for key in self
            .inspect
            .held
            .take()
            .into_iter()
            .flat_map(|held| held.keys)
        {
            tx.send_key(key);
        }
        true
    }
}
