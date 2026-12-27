//! What is typed while the terminal has the keyboard. Nearly all of it is for the program in it;
//! what Maia keeps has Ctrl and Shift held, which programs in terminals do not hear of.

use maia_config::Command;
use maia_config::keys::{CONTROL_APART, Match};
use maia_term::Key as Told;
use rune::{Ime, Key, KeyEvent, Mods, Tx};

use super::paste::paste;
use super::{FIND, modifiers};
use crate::app::App;
use crate::keys;

/// The commands whose keys work in the terminal as they do elsewhere.
const KEPT: &[Command] = &[
    Command::TerminalPanel,
    Command::NewTerminal,
    Command::CloseTerminal,
    Command::NextTerminal,
    Command::PrevTerminal,
    Command::FindInTerminal,
    Command::OpenTerminal,
    Command::NextTab,
    Command::PrevTab,
    Command::Palette,
    Command::RunTask,
];

/// The keys held for what Maia keeps.
pub const HELD: &[&str] = if CONTROL_APART {
    &["Ctrl"]
} else {
    &["Ctrl", "Shift"]
};

/// What is done here with Ctrl and Shift held, as other terminals do it.
enum Own {
    Run(Command),
    Copy,
    Paste,
}

fn own(event: &KeyEvent) -> Option<Own> {
    let mods = event.mods;
    if mods.shift && keys::plain(mods) && event.key == Key::Insert {
        return Some(Own::Paste);
    }
    // Command says enough: no program hears of it.
    if !mods.cmd || mods.alt || !(mods.shift || CONTROL_APART) {
        return None;
    }
    Some(match event.key {
        Key::Command('t') => Own::Run(Command::NewTerminal),
        Key::Command('w') => Own::Run(Command::CloseTerminal),
        Key::Command('f') => Own::Run(Command::FindInTerminal),
        Key::PageDown => Own::Run(Command::NextTerminal),
        Key::PageUp => Own::Run(Command::PrevTerminal),
        Key::Command('c') => Own::Copy,
        Key::Command('v') => Own::Paste,
        _ => return None,
    })
}

/// A key as programs in a terminal know it; text is told apart from it.
fn told(key: &Key) -> Option<Told> {
    Some(match key {
        Key::Up => Told::Up,
        Key::Down => Told::Down,
        Key::Left => Told::Left,
        Key::Right => Told::Right,
        Key::Home => Told::Home,
        Key::End => Told::End,
        Key::Insert => Told::Insert,
        Key::Delete => Told::Delete,
        Key::PageUp => Told::PageUp,
        Key::PageDown => Told::PageDown,
        Key::Enter => Told::Enter,
        Key::Tab => Told::Tab,
        Key::Backspace => Told::Backspace,
        Key::Escape => Told::Escape,
        Key::Function(number) => Told::Function(*number),
        Key::Command(letter) => Told::Character(*letter),
        _ => return None,
    })
}

impl App {
    /// Whether the search field of the terminal has the keyboard.
    fn searches_terminal(tx: &Tx) -> bool {
        tx.focused().is_some_and(|key| key.ends_with(FIND))
    }

    /// Whether what is typed is for the terminal or for the search in it.
    pub(crate) fn terminal_listens(&self, tx: &Tx) -> bool {
        self.terminal.is_open() && (self.terminal.has_keys || Self::searches_terminal(tx))
    }

    /// A key press, before the files get it. True when the terminal took it.
    pub(crate) fn terminal_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.terminal_listens(tx) {
            return false;
        }
        let searching = Self::searches_terminal(tx);
        if let Some(command) = self.kept(event, tx.key_base()) {
            self.run(command, tx);
            return true;
        }
        if searching {
            return self.search_key(event, tx);
        }
        match own(event) {
            Some(Own::Run(command)) => self.run(command, tx),
            Some(Own::Copy) => self.copy_from_terminal(tx),
            Some(Own::Paste) => paste(tx),
            None => return self.told_terminal(event, tx),
        }
        true
    }

    /// The command bound to this key, when it is one that works in the terminal.
    fn kept(&self, event: &KeyEvent, base: Option<char>) -> Option<Command> {
        let chord = keys::known(&self.keymap, keys::chord(event)?, base);
        match self.keymap.find(&[chord]) {
            Match::Command(command) | Match::Start(Some(command)) if KEPT.contains(&command) => {
                Some(command)
            }
            _ => None,
        }
    }

    fn search_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        match (&event.key, own(event)) {
            (Key::Escape, _) => self.end_terminal_search(tx),
            (Key::Enter, _) => self.step_terminal_search(!event.mods.shift),
            // The field keeps its own copying and pasting.
            (_, Some(Own::Run(command))) => self.run(command, tx),
            _ => return false,
        }
        true
    }

    /// Passes a key on to the program.
    fn told_terminal(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(shell) = self.terminal.shells.shown() else {
            return false;
        };
        if CONTROL_APART && event.mods.cmd {
            return false;
        }
        let held = modifiers(event.mods);
        match &event.key {
            // What an input method puts together is its own until it is done.
            Key::Text(_) if !self.terminal.composing.is_empty() => return false,
            // Control is heard with the letter it makes a sign of.
            Key::Text(text) if held.ctrl && !held.alt => {
                for letter in text.chars() {
                    shell.key(Told::Character(letter), held);
                }
            }
            // With both held, or with Option, the keyboard has made another letter of it already.
            Key::Text(text) => shell.text(text, held.alt && !held.ctrl && !CONTROL_APART),
            key => match told(key) {
                Some(key) => shell.key(key, held),
                None => return false,
            },
        }
        shell.select_nothing();
        self.terminal.stir(tx.clock());
        true
    }
}

/// What an input method makes of the keys: put together at the cursor, then typed.
pub fn composed(app: &mut App, news: &Ime, tx: &mut Tx) -> bool {
    if !app.terminal.has_keys {
        return false;
    }
    match news {
        Ime::Preedit(text, ..) => app.terminal.composing.clone_from(text),
        Ime::Commit(text) => {
            app.terminal.composing.clear();
            if let Some(shell) = app.terminal.shells.shown() {
                shell.text(text, false);
            }
        }
        Ime::Disabled => app.terminal.composing.clear(),
        _ => return false,
    }
    app.terminal.stir(tx.clock());
    true
}

/// Keys like Ctrl went down or up: links are looked for while Ctrl is held.
pub fn held(app: &mut App, mods: Mods, tx: &mut Tx) {
    let cell = app.terminal_cell();
    let terminal = &mut app.terminal;
    let seeks = mods.cmd && terminal.pointer.is_some();
    if seeks == terminal.seeks {
        return tx.live_only();
    }
    terminal.seeks = seeks;
    if let Some(shell) = terminal.shells.shown() {
        shell.forget_links();
    }
    terminal.seek(cell);
}
