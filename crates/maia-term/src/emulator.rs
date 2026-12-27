//! From the bytes of programs to what is on the screen.

use vte::Parser;

use crate::screen::control::{COMMAND_BYTES, Hand};
use crate::screen::{Screen, Size};

/// A screen and what turns output into changes to it.
pub struct Emulator {
    /// What the output drew.
    pub screen: Screen,
    parser: Parser<COMMAND_BYTES>,
    within: Within,
    /// The start of a character whose other bytes are still to come.
    partial: Vec<u8>,
}

/// What the next byte is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Within {
    Text,
    /// An escape sequence, which the parser knows the state of.
    Sequence,
}

impl std::fmt::Debug for Emulator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emulator")
            .field("within", &self.within)
            .finish_non_exhaustive()
    }
}

impl Emulator {
    /// An empty screen of this size.
    pub fn new(size: Size) -> Self {
        Self {
            screen: Screen::new(size),
            parser: Parser::default(),
            within: Within::Text,
            partial: Vec::new(),
        }
    }

    /// Carries out what a program wrote. It may be cut anywhere, also inside a character or a
    /// sequence.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let used = match self.within {
                Within::Text => self.text(rest),
                Within::Sequence => self.sequence(rest),
            };
            rest = rest.get(used..).unwrap_or_default();
        }
        self.screen.changed();
    }

    /// Writes the text up to the next escape sequence. Returns how many bytes that was.
    fn text(&mut self, bytes: &[u8]) -> usize {
        let end = memchr::memchr(0x1b, bytes);
        let text = bytes.get(..end.unwrap_or(bytes.len())).unwrap_or_default();
        if self.partial.is_empty() {
            self.write(text);
        } else {
            let mut joined = std::mem::take(&mut self.partial);
            joined.extend_from_slice(text);
            self.write(&joined);
        }
        if end.is_some() {
            if !std::mem::take(&mut self.partial).is_empty() {
                self.screen.write("\u{fffd}");
            }
            self.within = Within::Sequence;
        }
        text.len()
    }

    /// Writes text, a sign for what is not UTF-8, and keeps the character it may end within.
    fn write(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        loop {
            let error = match std::str::from_utf8(rest) {
                Ok(text) => return self.screen.write(text),
                Err(error) => error,
            };
            let (valid, after) = rest.split_at(error.valid_up_to());
            self.screen
                .write(std::str::from_utf8(valid).unwrap_or_default());
            let Some(wrong) = error.error_len() else {
                self.partial = after.to_vec();
                return;
            };
            match after.first() {
                // A control character of eight bits.
                Some(&byte @ 0x80..=0x9f) if wrong == 1 => self.screen.control(byte),
                _ => self.screen.write("\u{fffd}"),
            }
            rest = after.get(wrong..).unwrap_or_default();
        }
    }

    /// Hands bytes to the parser until a sequence is done. Returns how many it took.
    fn sequence(&mut self, bytes: &[u8]) -> usize {
        let mut hand = Hand {
            screen: &mut self.screen,
            done: false,
        };
        let used = self.parser.advance_until_terminated(&mut hand, bytes);
        // After a sequence that did nothing the parser went on with the text by itself. It may
        // be inside a character then, or at the start of the next sequence, and has to go on.
        let last = used.checked_sub(1).and_then(|last| bytes.get(last));
        let is_whole = last.is_some_and(|&last| last.is_ascii() && last != 0x1b);
        if hand.done && is_whole {
            self.within = Within::Text;
        }
        used
    }
}
