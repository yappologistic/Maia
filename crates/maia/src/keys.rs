//! From the keys Rune hears to the ones commands are bound to.

use maia_config::keys::{CONTROL_APART, Chord, Input, Key, Match};
use maia_config::{Command, Keymap};
use rune::{Key as Heard, KeyEvent, Mods, PointerButton};

/// Seconds between the keys of one that takes several.
const PATIENCE: f64 = 1.5;
/// The same where the first key is for something by itself, which waits for as long.
const ALONE: f64 = 0.7;

/// The keys pressed so far of one that takes several, and when the last was.
#[derive(Clone, Debug, Default)]
pub struct Pressed {
    keys: Vec<Chord>,
    at: f64,
    /// What they are for when no other follows.
    alone: Option<Command>,
}

/// The chord to look for: the one that was heard, or that of what the key types without Shift, `base`,
/// when only that one means something. Ctrl+Shift+5 is heard as `%`, and as other signs on other
/// keyboards.
pub fn known(keymap: &Keymap, chord: Chord, base: Option<char>) -> Chord {
    let bare = bare(chord, base);
    if !keymap.starts(chord) && keymap.starts(bare) {
        bare
    } else {
        chord
    }
}

/// `chord` with what its key types without Shift in place of the sign that Shift made of it.
pub fn bare(chord: Chord, base: Option<char>) -> Chord {
    match (chord.input, base) {
        (Input::Key(Key::Letter(sign)), Some(base)) if chord.shift && !sign.is_alphanumeric() => {
            Chord {
                input: Input::Key(Key::Letter(base)),
                ..chord
            }
        }
        _ => chord,
    }
}

/// What a key comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    /// Nothing here.
    Nothing,
    /// The start of something: the next key says what.
    Start,
    /// A command.
    Run(Command),
}

impl Pressed {
    /// `chord` was pressed at `now`, on the window's clock.
    pub fn press(&mut self, keymap: &Keymap, chord: Chord, now: f64) -> Meaning {
        if now - self.at >= PATIENCE {
            self.keys.clear();
        }
        (self.at, self.alone) = (now, None);
        self.keys.push(chord);
        let mut found = keymap.find(&self.keys);
        if found == Match::None && self.keys.len() > 1 {
            // Not a run after all, but the last key may mean something by itself.
            self.keys = vec![chord];
            found = keymap.find(&self.keys);
        }
        match found {
            Match::Start(alone) => {
                self.alone = alone;
                Meaning::Start
            }
            Match::None => {
                self.keys.clear();
                Meaning::Nothing
            }
            Match::Command(command) => {
                self.keys.clear();
                Meaning::Run(command)
            }
        }
    }

    /// The command that the keys so far are for, once no other has followed for a while.
    pub fn alone(&mut self, now: f64) -> Option<Command> {
        let command = self.alone.filter(|_| now >= self.at + ALONE)?;
        *self = Self::default();
        Some(command)
    }

    /// Lets go of the keys so far once none can follow any more. True when there were some.
    pub fn forget(&mut self, now: f64) -> bool {
        let over = !self.keys.is_empty() && self.alone.is_none() && now >= self.at + PATIENCE;
        if over {
            *self = Self::default();
        }
        over
    }

    /// When to ask [`alone`](Self::alone) and [`forget`](Self::forget) again.
    pub fn due(&self) -> Option<f64> {
        let waits = if self.alone.is_some() {
            ALONE
        } else {
            PATIENCE
        };
        (!self.keys.is_empty()).then_some(self.at + waits)
    }

    /// The keys pressed so far, for whoever shows what may follow.
    pub fn so_far(&self) -> &[Chord] {
        &self.keys
    }
}

/// The chord of a key press. `None` for keys that nothing can be bound to.
pub fn chord(event: &KeyEvent) -> Option<Chord> {
    let mut mods = event.mods;
    let key = match &event.key {
        Heard::Command(letter) => {
            mods.cmd = true;
            of_letter(*letter)
        }
        Heard::Text(text) => {
            let mut letters = text.chars();
            of_letter(letters.next().filter(|_| letters.next().is_none())?)
        }
        Heard::Function(number) => Key::Function(*number),
        other => Key::Named(name_of(other)?),
    };
    let mut chord = held(mods, Input::Key(key));
    // A sign that Shift is needed for is that sign, not Shift with it.
    let sign = matches!(key, Key::Letter(letter) if !letter.is_alphanumeric());
    chord.shift &= chord.ctrl || chord.control || !sign;
    Some(chord)
}

fn of_letter(letter: char) -> Key {
    match letter {
        ' ' => Key::Named("Space"),
        letter => Key::Letter(letter.to_lowercase().next().unwrap_or(letter)),
    }
}

/// `input` with the keys that are held.
fn held(mods: Mods, input: Input) -> Chord {
    Chord {
        ctrl: mods.cmd,
        // Elsewhere it is the key for commands, and Rune reports it as that one too. Both together
        // are another key than that one alone: Control with Command and F fills the screen.
        control: mods.ctrl && (CONTROL_APART || !mods.cmd),
        alt: mods.alt,
        shift: mods.shift,
        input,
    }
}

/// The key held with a letter for the switches of a sheet.
pub const SWITCH: &str = if CONTROL_APART { "Control" } else { "Alt" };

/// The letter of a switch, when that is what was pressed.
pub fn switch(event: &KeyEvent) -> Option<String> {
    let Heard::Text(letter) = &event.key else {
        return None;
    };
    let held = if CONTROL_APART {
        event.mods.ctrl
    } else {
        event.mods.alt
    };
    held.then(|| letter.to_lowercase())
}

/// Whether a key asks for the menu of what the keyboard is at.
pub fn asks_for_menu(event: &KeyEvent) -> bool {
    event.key == Heard::ContextMenu || event.key == Heard::Function(10) && event.mods.shift
}

/// Whether no key is held but Shift.
pub fn plain(mods: Mods) -> bool {
    !(mods.cmd || mods.ctrl || mods.alt)
}

/// Whether what is typed with these keys held is text. Option types signs of its own.
pub fn types(mods: Mods) -> bool {
    plain(Mods {
        alt: mods.alt && !CONTROL_APART,
        ..mods
    })
}

/// Whether what is dragged is to be copied, and whether it is to be moved, by the keys held; with
/// both it is linked to.
pub fn dragging(mods: Mods) -> (bool, bool) {
    if CONTROL_APART {
        (mods.alt, mods.cmd)
    } else {
        (mods.cmd, mods.shift)
    }
}

/// The chord of a button of the mouse besides the two everything is pressed with.
pub fn of_mouse(button: PointerButton, mods: Mods) -> Option<Chord> {
    let number = match button {
        PointerButton::Middle => 3,
        PointerButton::Back => 4,
        PointerButton::Forward => 5,
        _ => return None,
    };
    Some(held(mods, Input::Mouse(number)))
}

fn name_of(key: &Heard) -> Option<&'static str> {
    Some(match key {
        Heard::Enter => "Enter",
        Heard::Backspace => "Backspace",
        Heard::Delete => "Delete",
        Heard::Left => "Left",
        Heard::Right => "Right",
        Heard::Up => "Up",
        Heard::Down => "Down",
        Heard::Home => "Home",
        Heard::End => "End",
        Heard::PageUp => "PageUp",
        Heard::PageDown => "PageDown",
        Heard::Insert => "Insert",
        Heard::Escape => "Escape",
        Heard::Tab => "Tab",
        Heard::ContextMenu => "Menu",
        _ => return None,
    })
}

/// The keys of `command` as key caps show them.
pub fn caps(keymap: &Keymap, command: Command) -> Vec<String> {
    keymap
        .first(command)
        .map(|binding| binding.iter().flat_map(|chord| chord.parts()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn event(key: Heard, held: &str) -> KeyEvent {
        let ctrl = held.contains('c');
        let mods = Mods {
            shift: held.contains('s'),
            alt: held.contains('a'),
            ctrl: ctrl && !CONTROL_APART,
            cmd: ctrl,
            ..Mods::default()
        };
        KeyEvent { key, mods }
    }

    #[test]
    fn every_kind_of_key_can_be_bound() {
        for (key, held, written) in [
            (Heard::Command('w'), "c", "Ctrl+W"),
            (Heard::Command('t'), "cs", "Ctrl+Shift+T"),
            (Heard::Command(' '), "c", "Ctrl+Space"),
            (Heard::Text("J".into()), "s", "Shift+J"),
            (Heard::Text("?".into()), "s", "?"),
            (Heard::Text(" ".into()), "", "Space"),
            (Heard::Left, "a", "Alt+Left"),
            (Heard::Enter, "cs", "Ctrl+Shift+Enter"),
            (Heard::Function(5), "", "F5"),
            (Heard::ContextMenu, "", "Menu"),
        ] {
            assert_eq!(
                chord(&event(key.clone(), held)),
                Chord::parse(written),
                "{key:?} {held}"
            );
        }
        // Control where commands are given with another key: letters come as text.
        let mods = Mods {
            ctrl: true,
            ..Mods::default()
        };
        let key = Heard::Text("t".into());
        let apart = chord(&KeyEvent { key, mods }).unwrap();
        assert!(apart.control && !apart.ctrl && !types(mods));
        let both = Mods { cmd: true, ..mods };
        let fills = chord(&KeyEvent {
            key: Heard::Command('f'),
            mods: both,
        });
        let filters = Chord::parse("Ctrl+F");
        assert_eq!(fills == filters, !CONTROL_APART, "{fills:?}");
        assert_eq!(chord(&event(Heard::CapsLock, "")), None);
        assert_eq!(chord(&event(Heard::Text("ab".into()), "")), None);
    }

    #[test]
    fn a_run_of_keys_waits_only_so_long() {
        let own = BTreeMap::from([
            ("home".to_owned(), vec!["G, H".to_owned()]),
            ("refresh".to_owned(), vec!["H".to_owned()]),
        ]);
        let keymap = Keymap::new(&own);
        let [g, h] = ["G", "H"].map(|key| Chord::parse(key).unwrap());
        let mut pressed = Pressed::default();
        assert_eq!(pressed.press(&keymap, g, 10.0), Meaning::Start);
        assert_eq!(pressed.so_far(), [g]);
        assert_eq!(pressed.press(&keymap, h, 11.0), Meaning::Run(Command::Home));
        assert_eq!(pressed.press(&keymap, g, 20.0), Meaning::Start);
        assert_eq!(
            pressed.press(&keymap, h, 22.0),
            Meaning::Run(Command::Refresh)
        );
        assert_eq!(pressed.so_far(), []);
        // The second key does not go with the first, but means something by itself.
        pressed.press(&keymap, g, 30.0);
        pressed.press(&keymap, g, 30.1);
        assert_eq!(pressed.press(&keymap, h, 30.2), Meaning::Run(Command::Home));
    }

    #[test]
    fn keys_that_are_the_start_of_others_are_done_when_none_follows() {
        let own = BTreeMap::from([
            ("home".to_owned(), vec!["G, H".to_owned()]),
            ("refresh".to_owned(), vec!["G".to_owned()]),
        ]);
        let keymap = Keymap::new(&own);
        let [g, h] = ["G", "H"].map(|key| Chord::parse(key).unwrap());
        let mut pressed = Pressed::default();
        assert_eq!(pressed.press(&keymap, g, 10.0), Meaning::Start);
        assert_eq!(pressed.alone(10.1), None);
        assert_eq!(pressed.press(&keymap, h, 10.2), Meaning::Run(Command::Home));
        assert_eq!((pressed.alone(20.0), pressed.due()), (None, None));
        pressed.press(&keymap, g, 30.0);
        let due = pressed.due().unwrap();
        assert_eq!(pressed.alone(due), Some(Command::Refresh));
        assert_eq!((pressed.alone(due), pressed.so_far().len()), (None, 0));
    }
}
