//! A key that is held down. The desktop sends it again and again, about thirty times a second,
//! and nobody means that as a second answer: a held Delete would take file after file, a held
//! Return would say yes to a question before anybody could read it. So what a held key goes on
//! doing is listed here, and everything else happens once for each press.

use maia_config::Command;
use maia_config::keys::Match;
use maia_config::settings::CharKeyAction;
use rune::{Key, KeyEvent, Tx};

use crate::app::App;
use crate::keys;

/// Whether `command` is done again while its keys are held: only what goes on along a way, and
/// nothing that changes a file or closes something.
pub fn repeats(command: Command) -> bool {
    matches!(
        command,
        Command::Back
            | Command::Forward
            | Command::Up
            | Command::NextTab
            | Command::PrevTab
            | Command::MoveTabLeft
            | Command::MoveTabRight
            | Command::FocusNextPanel
            | Command::FocusPrevPanel
            | Command::NextTerminal
            | Command::PrevTerminal
            | Command::ZoomIn
            | Command::ZoomOut
            | Command::FontBigger
            | Command::FontSmaller
    )
}

impl App {
    /// Whether what has the keyboard hears `event` again while it is held.
    pub(crate) fn goes_on(&self, event: &KeyEvent, tx: &Tx) -> bool {
        let is_over = self.over.popup.is_some() || self.over.dialog.is_some();
        // Programs in the terminal hear a held key as they do in any other.
        if !is_over && !self.is_viewing() && self.terminal_listens(tx) {
            return true;
        }
        match &event.key {
            Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::PageUp
            | Key::PageDown
            | Key::Home
            | Key::End
            | Key::Tab
            | Key::Backspace => true,
            Key::Text(_) if tx.text_focused() => true,
            Key::Text(sign) if matches!(sign.as_str(), "+" | "=" | "-") => !is_over,
            // Goes from name to name.
            Key::Text(letter) => {
                !is_over
                    && !self.is_viewing()
                    && self.lists_keys()
                    && self.settings.char_key_action != CharKeyAction::TriggerHotkey
                    && !letter.trim().is_empty()
            }
            _ => false,
        }
    }

    /// A held key that means nothing more to what has the keyboard. True when it ends here;
    /// otherwise a field may still go on with it, which deletes letter after letter.
    pub(crate) fn key_again(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        // A field behind them must not get it.
        if self.over.popup.is_some() || self.is_viewing() {
            return true;
        }
        if self.over.dialog.is_some() {
            return false;
        }
        let Some(chord) = keys::chord(event) else {
            return false;
        };
        if tx.text_focused() && chord.edits() {
            return false;
        }
        let chord = keys::known(&self.keymap, chord, tx.key_base());
        match self.keymap.find(&[chord]) {
            Match::Command(command) => {
                self.run(command, tx);
                true
            }
            _ => false,
        }
    }
}
