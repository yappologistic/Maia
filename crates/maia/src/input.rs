//! What a key press does, from the whole window down to the list.

mod list;
mod wheel;

use maia_config::Command;
use maia_config::keys::{Chord, Input};
use maia_config::settings::CharKeyAction;
use rune::{Key, KeyEvent, Mods, PointerButton, PointerEvent, Tx};

pub use list::Typing;
pub use wheel::wheel;

use crate::app::App;
use crate::chrome;
use crate::find::rows;
use crate::keys::{self, Meaning, Pressed};
use crate::pointer::Clicks;
use crate::tab::Tab;

/// Hears of every press of a button: notes where the pointer is, for a menu to open there.
pub fn pointed(app: &mut App, button: PointerButton, at: PointerEvent, tx: &mut Tx) {
    let point = [at.window_x, at.window_y];
    app.input.pointed = Some(point);
    if button == PointerButton::Primary {
        let interval = tx.double_click_interval();
        app.input
            .clicks
            .down((tx.clock(), point), interval, at.touch());
    } else {
        app.input.clicks = Clicks::default();
    }
    app.input.by_keys = false;
    app.input.early = None;
    app.hold_no_keys();
}

/// Every key press comes here first. True when it was for Maia, not for a field.
pub fn key(app: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    app.input.pointed = None;
    if !tx.key_repeat() {
        app.input.early = None;
    }
    let in_field = tx.text_focused();
    let is_taken = app
        .key_over_all(event, tx)
        .or_else(|| app.key_in_part(event, in_field, tx))
        .unwrap_or_else(|| app.key_of_command(event, in_field, tx));
    // Only now: what the key does goes by what was seen when it was pressed.
    app.input.by_keys |= moves(&event.key);
    is_taken
}

/// A button of the mouse that nothing under the pointer had a use for. True when a command has it.
pub fn button(app: &mut App, button: PointerButton, tx: &mut Tx) -> bool {
    if app.over.popup.is_some() || app.over.dialog.is_some() || app.is_viewing() {
        return false;
    }
    let Some(chord) = keys::of_mouse(button, tx.mods()) else {
        return false;
    };
    app.press_chord(chord, tx)
}

/// Whether `key` is one that goes from one thing to another. Others are pressed beside the pointer
/// too, as those that copy.
fn moves(key: &Key) -> bool {
    matches!(
        key,
        Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Tab
    )
}

impl App {
    /// Whether the item `id` of `tab` is marked as the one the keyboard is at, while the list has
    /// the keyboard. In the manner of Windows a press of the pointer takes the mark away, but not
    /// from an item that the next key is for without being chosen: one that the pointer let go, and
    /// the first that a filter found.
    pub fn marks_cursor(&self, tab: &Tab, id: u32) -> bool {
        let is_let_go = || tab.choice.cursor == Some(id) && !tab.choice.marks.has(id);
        // That of macOS shows where the keyboard is by what is chosen. The mark is there when that
        // does not say it: the keys went on and chose nothing, or nothing is chosen.
        if self.look.is_mac() && (tab.choice.is_apart_at(id) || !tab.choice.marks.is_empty()) {
            return tab.choice.is_apart_at(id) && tab.choice.shows_cursor(&tab.view, id);
        }
        let is_seen = self.input.by_keys
            || self.look.style == maia_ui::Style::Own
            || is_let_go()
            || !tab.filter.text.is_empty();
        is_seen && tab.choice.shows_cursor(&tab.view, id)
    }

    /// Whether nothing shows yet that the keyboard is at the first item of the list in front. It is
    /// shown from now on, for the key that would have opened it. Explorer opens nothing either
    /// where nothing is chosen.
    pub fn first_was_hidden(&mut self) -> bool {
        let tab = self.tab();
        // One that stands in front of the others is seen without a mark.
        let first = tab.first().filter(|_| tab.in_front().is_none());
        let is_hidden = first.is_some_and(|first| !self.marks_cursor(tab, first));
        self.input.by_keys |= is_hidden;
        is_hidden
    }

    /// A key for what goes before everything else: the letters over what can be pressed, a menu,
    /// and a key that is held.
    fn key_over_all(&mut self, event: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.input.hints.is_some() {
            if !tx.key_repeat() {
                self.hint_key(event, tx);
            }
            return Some(true);
        }
        // Over menus and dialogs as well.
        let own = self.keymap.bindings(Command::Hints);
        if keys::chord(event).is_some_and(|chord| own.iter().any(|own| *own == [chord])) {
            Self::show_hints(tx);
            return Some(true);
        }
        if tx.key_repeat() && !self.goes_on(event, tx) {
            return Some(self.key_again(event, tx));
        }
        let is_menu = self.over.popup.is_some();
        is_menu.then(|| self.menu_key(event, tx))
    }

    /// A key for the part of the window that has the keyboard.
    fn key_in_part(&mut self, event: &KeyEvent, in_field: bool, tx: &mut Tx) -> Option<bool> {
        let is_free = self.over.dialog.is_none();
        if is_free && self.holds_key(event) {
            return Some(true);
        }
        if is_free && !in_field && event.key == Key::Escape && self.close_quick_look() {
            return Some(true);
        }
        if is_free
            && (self.viewer_key(event, tx)
                || self.terminal_key(event, tx)
                || self.picker_key(event, tx))
        {
            return Some(true);
        }
        if self.underway.rename.is_some() && event.key == Key::Escape {
            self.rename_never(tx);
            return Some(true);
        }
        if in_field && (is_free && self.preview_field_key(event, tx) || self.field_key(event, tx)) {
            return Some(true);
        }
        if !is_free {
            return Some(self.dialog_key(event, tx));
        }
        if !in_field && tx.focused().is_some() && tx.focus_visible() {
            // At a button that Tab led to.
            match event.key {
                // On to the next one, not into the next panel.
                Key::Tab => return Some(false),
                // The slider below the pictures goes by these, which are the list's else.
                Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
                    if chrome::is_at_size(self.panels.active(), tx) =>
                {
                    return Some(false);
                }
                // The answer that has the keyboard is pressed, not what is in the list behind it.
                Key::Enter if self.page_asks() && !rows::is_free(tx) => return Some(false),
                Key::Escape if !self.page_asks() => {
                    tx.blur();
                    return Some(true);
                }
                _ => {}
            }
        }
        let is_taken = self.page_key(event, tx)
            || !in_field && (self.show_key(event, tx) || self.lists_keys() && self.list_key(event));
        is_taken.then_some(true)
    }

    /// A key that no part has a use for: one of a command, or a letter.
    fn key_of_command(&mut self, event: &KeyEvent, in_field: bool, tx: &mut Tx) -> bool {
        let Some(chord) = keys::chord(event) else {
            return false;
        };
        let chord = if self.input.pressed.so_far().is_empty() {
            keys::known(&self.keymap, chord, tx.key_base())
        } else {
            // The key after others.
            keys::bare(chord, tx.key_base())
        };
        if in_field && chord.edits() {
            return false;
        }
        let is_letter =
            matches!(&event.key, Key::Text(text) if text != " ") && event.mods == Mods::default();
        let types = self.settings.char_key_action != CharKeyAction::TriggerHotkey;
        if is_letter && !in_field && types {
            return self.typed(event, tx);
        }
        self.press_chord(chord, tx) || !in_field && self.typed(event, tx)
    }

    /// Does what `chord` means after the ones before it. False when that is nothing.
    fn press_chord(&mut self, chord: Chord, tx: &mut Tx) -> bool {
        match self.input.pressed.press(&self.keymap, chord, tx.clock()) {
            Meaning::Run(command) => self.run_of(chord, command, tx),
            Meaning::Start => {}
            Meaning::Nothing => return false,
        }
        true
    }

    /// Runs the command that the keys so far are for, once no other has followed for a while.
    /// True when there was one.
    pub fn poll_pressed(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let last = self.input.pressed.so_far().last().copied();
        let command = self.input.pressed.alone(clock);
        let Some((chord, command)) = last.zip(command) else {
            return false;
        };
        self.run_of(chord, command, tx);
        true
    }

    /// Runs `command`, which `chord` stands for. A key shows first which item it opens, where that
    /// was not to be seen. A button of the mouse does not, nor a command chosen by its name.
    fn run_of(&mut self, chord: Chord, command: Command, tx: &mut Tx) {
        let by_key = matches!(chord.input, Input::Key(_));
        let is_return = chord == Chord::bare(Input::Key(maia_config::keys::Key::Named("Enter")));
        let command = if self.look.is_mac() && is_return && command == Command::Rename {
            match self.return_of_mac() {
                Some(command) => command,
                None => {
                    return self
                        .notices
                        .say("Choose one item to give it a name with Return");
                }
            }
        } else {
            command
        };
        if command == Command::Activate && by_key && self.first_was_hidden() {
            return;
        }
        // Only the style of macOS has a key for it, which may be played on another system.
        if command == Command::QuickLook && self.look.is_mac() {
            return self.quick_look();
        }
        self.run(command, tx);
    }

    /// What Return means in the style of macOS, where it gives a name to the one item that is chosen
    /// in a list. It opens what another program asked for, and what cannot get a name, as a drive.
    /// With several chosen it does nothing, as in Finder: one more Return would do something to all
    /// of them.
    fn return_of_mac(&self) -> Option<Command> {
        if self.picking.is_some() || !self.has_targets() || !self.can(Command::Rename) {
            return Some(Command::Activate);
        }
        (self.tab().first_meant(2).1 == 1).then_some(Command::Rename)
    }

    /// A key in a field: what the list or the window still takes of it.
    fn field_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        let is_in = |tx: &Tx, key: &str| tx.focused().is_some_and(|at| at.ends_with(key));
        if event.key == Key::Escape && is_in(tx, chrome::SIDE_FILTER) {
            return self.close_side_filter(tx);
        }
        if !is_in(tx, &chrome::filter_key(id)) {
            return false;
        }
        match event.key {
            Key::Escape => self.clear_filter(id, tx),
            Key::Up | Key::Down | Key::PageUp | Key::PageDown if !event.mods.cmd => {
                return self.list_key(event);
            }
            _ => return false,
        }
        true
    }

    /// Escape: closes what was opened last, or undoes what narrows the list, one at a time.
    fn step_back(&mut self, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        if !self.input.pressed.so_far().is_empty() {
            self.input.pressed = Pressed::default();
            return true;
        }
        if !self.lists_keys() && self.close_page() {
            return true;
        }
        if self.tab_mut().deep.stop() {
            return true;
        }
        let tab = self.tab();
        if !tab.filter.text.is_empty() || tab.searches_contents() {
            self.clear_filter(id, tx);
        } else if tab.flat && tab.smart.is_none() {
            self.run(Command::ToggleFlatten, tx);
        } else if self.picking.is_some() {
            self.pick_nothing(tx);
        } else if !tab.choice.marks.is_empty() {
            self.tab_mut().choice.clear();
        } else if self.close_side_filter(tx) {
        } else if !self.underway.cut.is_empty() {
            self.underway.cut.clear();
        } else {
            return false;
        }
        true
    }
}
