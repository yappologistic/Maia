//! What keys and pasted text send to the program, as xterm does it.

use crate::mouse::Modifiers;

/// A key that does more than type text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they are the names on the keys")]
pub enum Key {
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    Insert,
    Delete,
    PageUp,
    PageDown,
    Enter,
    Tab,
    Backspace,
    Escape,
    /// F1 to F12, by number.
    Function(u8),
    /// The character on any other key, without Shift. Alone it types text, which is sent by
    /// itself; with Ctrl it is a control character.
    Character(char),
}

/// What a key sends; nothing for one that types text.
pub fn key_bytes(key: Key, held: Modifiers, application_cursor: bool) -> Vec<u8> {
    // One more than Shift, twice Alt and four times Ctrl.
    let held_code = 1 + u8::from(held.shift) + 2 * u8::from(held.alt) + 4 * u8::from(held.ctrl);
    let letter = |letter: char, application: bool| match held_code {
        1 if application => format!("\x1bO{letter}"),
        1 => format!("\x1b[{letter}"),
        code => format!("\x1b[1;{code}{letter}"),
    };
    let number = |number: u8| match held_code {
        1 => format!("\x1b[{number}~"),
        code => format!("\x1b[{number};{code}~"),
    };
    let sequence = match key {
        Key::Up => letter('A', application_cursor),
        Key::Down => letter('B', application_cursor),
        Key::Right => letter('C', application_cursor),
        Key::Left => letter('D', application_cursor),
        Key::Home => letter('H', application_cursor),
        Key::End => letter('F', application_cursor),
        Key::Insert => number(2),
        Key::Delete => number(3),
        Key::PageUp => number(5),
        Key::PageDown => number(6),
        Key::Function(1) => letter('P', true),
        Key::Function(2) => letter('Q', true),
        Key::Function(3) => letter('R', true),
        Key::Function(4) => letter('S', true),
        Key::Function(5) => number(15),
        Key::Function(at @ 6..=10) => number(at + 11),
        Key::Function(at @ (11 | 12)) => number(at + 12),
        Key::Function(_) => String::new(),
        Key::Tab if held.shift => "\x1b[Z".to_owned(),
        Key::Escape => "\x1b".to_owned(),
        Key::Enter => return with_alt(b'\r', held),
        Key::Tab => return with_alt(b'\t', held),
        Key::Backspace => return with_alt(if held.ctrl { 0x08 } else { 0x7f }, held),
        Key::Character(character) => {
            return control(character)
                .filter(|_| held.ctrl)
                .map(|byte| with_alt(byte, held))
                .unwrap_or_default();
        }
    };
    sequence.into_bytes()
}

/// Alt puts an escape before what a key sends.
fn with_alt(byte: u8, held: Modifiers) -> Vec<u8> {
    if held.alt {
        vec![0x1b, byte]
    } else {
        vec![byte]
    }
}

/// The control character of a key held with Ctrl.
fn control(character: char) -> Option<u8> {
    Some(match character.to_ascii_uppercase() {
        letter @ 'A'..='Z' => letter as u8 - b'@',
        ' ' | '2' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '6' => 0x1e,
        '/' | '-' | '7' => 0x1f,
        '8' => 0x7f,
        _ => return None,
    })
}

/// Typed text, with Alt held or not.
pub fn text_bytes(text: &str, alt: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() + 1);
    if alt {
        bytes.push(0x1b);
    }
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

/// Pasted text, with line breaks as Enter sends them, and marked as pasted when the program
/// asked for that. Of what is no text only tabs stay: a page can put what a key sends in between
/// its words. The end mark within the text, or Ctrl+C, which ends the paste for the shell, would
/// have what follows run as if it was typed.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let text = text.replace(|c: char| c.is_control() && !matches!(c, '\t' | '\r'), "");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}
