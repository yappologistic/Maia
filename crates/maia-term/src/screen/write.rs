//! Putting text on the screen.

use maia_base::text::columns;

use super::{Letters, Screen};
use crate::cell::{Looks, Style};
use crate::row::Edge;

/// What `` ` `` to `~` stand for as [`Letters::Lines`].
const LINES: [char; 31] = [
    '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻', '─', '⎼',
    '⎽', '├', '┤', '┴', '┬', '│', '≤', '≥', 'π', '≠', '£', '·',
];

impl Screen {
    /// Writes text that has control characters in it, but no escape sequences.
    pub(crate) fn write(&mut self, text: &str) {
        let mut rest = text;
        loop {
            let (plain, others) = rest.split_at(printable(rest.as_bytes()));
            if !plain.is_empty() {
                self.write_ascii(plain.as_bytes());
            }
            let mut characters = others.chars();
            let Some(character) = characters.next() else {
                return;
            };
            match character {
                '\0'..='\x1f' | '\u{80}'..='\u{9f}' => self.control(character as u8),
                _ => self.print(character),
            }
            rest = characters.as_str();
        }
    }

    /// Writes printable ASCII, a row's worth at a time.
    fn write_ascii(&mut self, text: &[u8]) {
        if self.modes.insert || !self.modes.wrap || self.cursor.letters == Letters::Lines {
            return text.iter().for_each(|&byte| self.print(byte as char));
        }
        let style = self.style();
        let mut rest = text;
        while !rest.is_empty() {
            if self.wrap_next {
                self.wrap(Edge::RunsOn);
            }
            let x = self.cursor.x;
            let (now, later) = rest.split_at(rest.len().min(self.columns - x));
            let link = self.link.clone();
            if let Some(row) = self.row(self.cursor.y) {
                row.write_ascii(x, now, style);
                if let Some(address) = link {
                    row.link(x, x + now.len(), &address);
                }
            }
            self.advance(now.len());
            rest = later;
        }
        self.last = text.last().map_or(' ', |&byte| byte as char);
    }

    /// Writes one character.
    pub(super) fn print(&mut self, character: char) {
        let character = match character {
            '`'..='~' if self.cursor.letters == Letters::Lines => LINES
                .get(character as usize - 0x60)
                .copied()
                .unwrap_or(character),
            '\x7f' => return,
            other => other,
        };
        let width = columns(character);
        if width == 0 {
            return self.mark(character);
        }
        if self.wrap_next && self.modes.wrap {
            self.wrap(Edge::RunsOn);
        }
        self.wrap_next = false;
        if self.cursor.x + width > self.columns {
            if self.modes.wrap {
                self.erase(self.cursor.y, self.cursor.x, self.columns);
                self.wrap(Edge::RunsOnShort);
            } else {
                self.cursor.x = self.columns - width;
            }
        }
        let (x, style, erased) = (self.cursor.x, self.style(), self.erased());
        let (insert, link) = (self.modes.insert, self.link.clone());
        if let Some(row) = self.row(self.cursor.y) {
            if insert {
                row.insert(x, width, erased);
            }
            row.write(x, character, width, style);
            if let Some(address) = link {
                row.link(x, x + width, &address);
            }
        }
        self.last = character;
        self.advance(width);
    }

    /// A combining mark goes with the character written before it. What only turns the
    /// direction of text is left out: it would show a line in another order than it has.
    fn mark(&mut self, mark: char) {
        if turns_text(mark) {
            return;
        }
        let column = if self.wrap_next {
            Some(self.cursor.x)
        } else {
            self.cursor.x.checked_sub(1)
        };
        if let Some(column) = column
            && let Some(row) = self.row(self.cursor.y)
        {
            row.mark(column, mark);
        }
    }

    fn style(&self) -> Style {
        let mut style = self.cursor.style;
        if self.link.is_some() {
            style.looks = style.looks.with(Looks::LINKED);
        }
        style
    }

    /// Goes on at the start of the next row.
    fn wrap(&mut self, edge: Edge) {
        if let Some(row) = self.row(self.cursor.y) {
            row.edge = edge;
        }
        self.cursor.x = 0;
        self.wrap_next = false;
        self.newline();
    }

    /// Moves the cursor past what was written.
    fn advance(&mut self, columns: usize) {
        self.cursor.x += columns;
        if self.cursor.x >= self.columns {
            self.cursor.x = self.columns - 1;
            self.wrap_next = true;
        }
    }
}

/// How many bytes at the start of `text` are printable ASCII.
fn printable(text: &[u8]) -> usize {
    let is_printable = |byte: &u8| (b' '..=b'~').contains(byte);
    // Whole chunks without a branch for each byte, which the compiler turns into a few wide
    // instructions.
    let (chunks, _) = text.as_chunks::<32>();
    let all = |chunk: &&[u8; 32]| {
        chunk
            .iter()
            .fold(true, |all, byte| all & is_printable(byte))
    };
    let start = 32 * chunks.iter().take_while(all).count();
    let rest = text.get(start..).unwrap_or_default();
    start
        + rest
            .iter()
            .position(|byte| !is_printable(byte))
            .unwrap_or(rest.len())
}

/// Whether `mark` only turns the direction of text, which can have it read as something else.
pub(super) fn turns_text(mark: char) -> bool {
    matches!(mark, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}
