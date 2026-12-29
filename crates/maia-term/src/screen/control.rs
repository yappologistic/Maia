//! Carrying out control characters and escape sequences.

use std::path::PathBuf;
use std::sync::Arc;

use maia_base::names::from_bytes;
use maia_base::text::turns;
use vte::{Params, ParamsIter, Perform};

use super::{CursorShape, Letters, Modes, Screen, Toward};
use crate::cell::{Colour, Looks, Style};
use crate::link::file_address;
use crate::mouse::{Encoding, Tracking};

/// Characters of a title that are kept.
const TITLE: usize = 200;

/// Bytes of an operating system command the parser keeps. What is longer comes cut off, and
/// half an address is worse than none.
pub(crate) const COMMAND_BYTES: usize = 4096;

/// The parser cuts a command into at most this many parts and drops the rest.
const COMMAND_PARTS: usize = 16;

/// How the prompts of a shell are marked that was started here and asked to mark them.
const OUR_PROMPTS: &[u8] = b"aid=maia";

/// Bytes of answers waiting to be sent. A program that asks this much does not read them.
const REPLIES: usize = 4096;

/// The screen as the parser drives it.
#[derive(Debug)]
pub(crate) struct Hand<'a> {
    pub screen: &'a mut Screen,
    /// A sequence was carried out, so plain text can follow.
    pub done: bool,
}

impl Perform for Hand<'_> {
    fn print(&mut self, character: char) {
        self.done = true;
        self.screen.print(character);
    }

    fn execute(&mut self, byte: u8) {
        self.screen.control(byte);
    }

    fn csi_dispatch(&mut self, parameters: &Params, between: &[u8], ignore: bool, action: char) {
        self.done = true;
        if !ignore {
            self.screen.sequence(parameters, between, action);
        }
    }

    fn esc_dispatch(&mut self, between: &[u8], ignore: bool, action: u8) {
        self.done = true;
        if !ignore {
            self.screen.escape(between, action);
        }
    }

    fn osc_dispatch(&mut self, parts: &[&[u8]], bell: bool) {
        // Ended the other way, its last byte is still to come.
        self.done = bell;
        self.screen.command(parts);
    }

    fn unhook(&mut self) {
        self.done = false;
    }

    fn terminated(&self) -> bool {
        self.done
    }
}

impl Screen {
    /// Carries out a control character.
    pub(crate) fn control(&mut self, byte: u8) {
        match byte {
            0x08 => self.go_to_column(self.cursor.x.saturating_sub(1)),
            0x09 => self.tab(1),
            0x0a..=0x0c | 0x84 => self.newline(),
            0x0d => self.go_to_column(0),
            0x85 => {
                self.newline();
                self.go_to_column(0);
            }
            _ => {}
        }
    }

    /// On to a tab stop, one in every eight columns. Text waiting to wrap still does.
    fn tab(&mut self, count: usize) {
        self.cursor.x = ((self.cursor.x / 8 + count) * 8).min(self.columns - 1);
    }

    fn escape(&mut self, between: &[u8], action: u8) {
        match (between, action) {
            ([], b'7') => self.saved = self.cursor,
            ([], b'8') => self.restore_cursor(),
            ([], b'D') => self.newline(),
            ([], b'E') => self.control(0x85),
            ([], b'M') => {
                if self.cursor.y == self.top {
                    self.shift(self.top, 1, Toward::Bottom);
                } else {
                    self.cursor.y = self.cursor.y.saturating_sub(1);
                }
                self.wrap_next = false;
            }
            ([], b'c') => self.reset(),
            ([b'('], b'0') => self.cursor.letters = Letters::Lines,
            ([b'('], _) => self.cursor.letters = Letters::Ascii,
            _ => {}
        }
    }

    fn sequence(&mut self, parameters: &Params, between: &[u8], action: char) {
        let mut numbers = parameters
            .iter()
            .map(|part| part.first().copied().unwrap_or(0));
        let first = numbers.next().unwrap_or(0);
        let second = numbers.next().unwrap_or(0);
        match (between, action) {
            ([], 'm') => self.cursor.style = styled(self.cursor.style, parameters),
            ([], 'A'..='H' | '`' | 'a' | 'd' | 'e' | 'f' | 'I' | 'Z') => {
                self.move_cursor(first, second, action);
            }
            ([], 'J' | 'K' | 'X') => self.erase_some(first, action),
            ([], '@' | 'P' | 'L' | 'M' | 'S' | 'T') => self.make_room(first, action),
            ([], 'b') => self.repeat(count(first)),
            ([], 'r') => self.set_region(first, second),
            ([], 's') => self.saved = self.cursor,
            ([], 'u') => self.restore_cursor(),
            ([] | [b'>'], 'c' | 'n') => self.answer(first, between, action),
            ([b'?'], 'h' | 'l') => parameters
                .iter()
                .flatten()
                .for_each(|&mode| self.set_mode(mode, action == 'h')),
            ([], 'h' | 'l') if first == 4 => self.modes.insert = action == 'h',
            ([b' '], 'q') => {
                self.shape = match first {
                    3 | 4 => CursorShape::Underline,
                    5 | 6 => CursorShape::Bar,
                    _ => CursorShape::Block,
                }
            }
            ([b'!'], 'p') => {
                self.cursor.style = Style::PLAIN;
                (self.top, self.bottom) = (0, self.rows.len() - 1);
                self.modes = Modes {
                    bracketed_paste: self.modes.bracketed_paste,
                    ..Modes::default()
                };
            }
            _ => {}
        }
    }

    fn move_cursor(&mut self, first: u16, second: u16, action: char) {
        let far = count(first);
        match action {
            'A' => self.go_up(far),
            'B' | 'e' => self.go_down(far),
            'C' | 'a' => self.go_to_column(self.cursor.x + far),
            'D' => self.go_to_column(self.cursor.x.saturating_sub(far)),
            'E' => {
                self.go_down(far);
                self.go_to_column(0);
            }
            'F' => {
                self.go_up(far);
                self.go_to_column(0);
            }
            'G' | '`' => self.go_to_column(far - 1),
            'd' => self.go_to(self.cursor.x, far - 1),
            'I' => self.tab(far),
            'Z' => self.go_to_column(self.cursor.x.div_ceil(8).saturating_sub(far) * 8),
            _ => self.go_to(count(second) - 1, far - 1),
        }
    }

    fn erase_some(&mut self, what: u16, action: char) {
        let (x, y, columns, rows) = (self.cursor.x, self.cursor.y, self.columns, self.rows.len());
        match (action, what) {
            ('X', _) => self.erase(y, x, x + count(what)),
            ('K', 0) => self.erase(y, x, columns),
            ('K', 1) => self.erase(y, 0, x + 1),
            ('K', 2) => self.erase(y, 0, columns),
            ('J', 0) => {
                self.erase(y, x, columns);
                (y + 1..rows).for_each(|y| self.erase(y, 0, columns));
            }
            ('J', 1) => {
                (0..y).for_each(|y| self.erase(y, 0, columns));
                self.erase(y, 0, x + 1);
            }
            ('J', 2) => (0..rows).for_each(|y| self.erase(y, 0, columns)),
            ('J', 3) if !self.is_alternate() => {
                self.history.clear();
                self.scrolled = 0;
            }
            _ => {}
        }
    }

    /// Inserts and removes cells and rows.
    fn make_room(&mut self, how_many: u16, action: char) {
        let (x, y, count, erased) = (self.cursor.x, self.cursor.y, count(how_many), self.erased());
        match action {
            '@' => {
                if let Some(row) = self.row(y) {
                    row.insert(x, count, erased);
                }
            }
            'P' => {
                if let Some(row) = self.row(y) {
                    row.remove(x, count, erased);
                }
            }
            'L' | 'M' if (self.top..=self.bottom).contains(&y) => {
                self.shift(
                    y,
                    count,
                    if action == 'M' {
                        Toward::Top
                    } else {
                        Toward::Bottom
                    },
                );
                self.go_to_column(0);
            }
            'S' => self.scroll_up(count),
            'T' => self.shift(self.top, count, Toward::Bottom),
            _ => {}
        }
    }

    /// Writes the last character again, at most a row of it: programs save bytes with it where
    /// they draw a line, and five bytes must not cost what a screen full of text does.
    fn repeat(&mut self, count: usize) {
        for _ in 0..count.min(self.columns) {
            self.print(self.last);
        }
    }

    fn set_region(&mut self, first: u16, last: u16) {
        let rows = self.rows.len();
        let top = count(first) - 1;
        let bottom = if last == 0 {
            rows
        } else {
            usize::from(last).min(rows)
        } - 1;
        if top < bottom {
            (self.top, self.bottom) = (top, bottom);
            self.go_to(0, 0);
        }
    }

    /// Answers what this terminal is, that it is there, and where the cursor is. Nothing a
    /// program wrote is ever sent back, as that would be typed into the shell.
    fn answer(&mut self, question: u16, between: &[u8], action: char) {
        if self.replies.len() > REPLIES {
            return;
        }
        match (between, action, question) {
            ([], 'c', 0) => self.replies.extend_from_slice(b"\x1b[?62;22c"),
            ([b'>'], 'c', 0) => self.replies.extend_from_slice(b"\x1b[>0;10;1c"),
            ([], 'n', 5) => self.replies.extend_from_slice(b"\x1b[0n"),
            ([], 'n', 6) => {
                let first = if self.modes.origin { self.top } else { 0 };
                let (row, column) = (self.cursor.y.saturating_sub(first) + 1, self.cursor.x + 1);
                self.replies
                    .extend_from_slice(format!("\x1b[{row};{column}R").as_bytes());
            }
            _ => {}
        }
    }

    fn set_mode(&mut self, mode: u16, on: bool) {
        match mode {
            1 => self.modes.application_cursor = on,
            6 => {
                self.modes.origin = on;
                self.go_to(0, 0);
            }
            7 => self.modes.wrap = on,
            25 => self.modes.cursor_shown = on,
            47 | 1047 | 1049 => self.show_alternate(on),
            2004 => self.modes.bracketed_paste = on,
            _ => {
                if let Some(tracking) = Tracking::of_mode(mode) {
                    self.mouse.tracking = if on { tracking } else { Tracking::Off };
                } else if let Some(encoding) = Encoding::of_mode(mode) {
                    if on {
                        self.mouse.encoding = encoding;
                    } else if self.mouse.encoding == encoding {
                        self.mouse.encoding = Encoding::Bytes;
                    }
                }
            }
        }
    }

    /// Carries out an operating system command: a title, a folder or a hyperlink.
    fn command(&mut self, parts: &[&[u8]]) {
        // Nothing tells that it was cut off, but one that fills the room very likely was.
        let length = parts.iter().map(|part| part.len()).sum::<usize>();
        let whole = length < COMMAND_BYTES && parts.len() < COMMAND_PARTS;
        match parts {
            [b"0" | b"2", title @ ..] => {
                let title = title.join(&b';');
                self.title = String::from_utf8_lossy(&title)
                    .chars()
                    .filter(|&c| !c.is_control() && !turns(c))
                    .take(TITLE)
                    .collect();
            }
            [b"7", address, ..] if whole => self.folder = file_address(address),
            [b"9", b"9", path @ ..] if whole => {
                let path = PathBuf::from(from_bytes(path.join(&b';')));
                self.folder = path.is_absolute().then_some(path);
            }
            // Those for the rest of a command are marked as another kind.
            [b"133", b"A", kinds @ ..]
                if !kinds
                    .iter()
                    .any(|kind| matches!(*kind, b"k=s" | b"k=c" | b"k=r")) =>
            {
                self.prompts += 1;
                self.marks = true;
                self.asked = kinds.contains(&OUR_PROMPTS).then(|| self.cursor_row());
            }
            [b"8", _, address @ ..] => {
                let address = address.join(&b';');
                self.link = std::str::from_utf8(&address)
                    .ok()
                    .filter(|address| {
                        let odd = |c: char| c.is_control() || turns(c);
                        whole && !address.is_empty() && !address.contains(odd)
                    })
                    .map(Arc::from);
            }
            _ => {}
        }
    }
}

/// A count: none, or none at all, means one.
fn count(number: u16) -> usize {
    usize::from(number.max(1))
}

/// `style` after a sequence that chooses colours and looks.
fn styled(mut style: Style, parameters: &Params) -> Style {
    let mut parts = parameters.iter();
    while let Some(part) = parts.next() {
        let code = part.first().copied().unwrap_or(0);
        match code {
            0 => style = Style::PLAIN,
            4 if part.get(1) == Some(&0) => style.looks = style.looks.without(Looks::UNDERLINE),
            1..=4 | 7..=9 | 21 => style.looks = style.looks.with(looks(code)),
            22 => style.looks = style.looks.without(Looks::BOLD.with(Looks::DIM)),
            23 | 24 | 27..=29 => style.looks = style.looks.without(looks(code - 20)),
            30..=37 => style.ink = Colour::Palette((code - 30) as u8),
            38 => style.ink = colour(part, &mut parts).unwrap_or(style.ink),
            39 => style.ink = Colour::Default,
            40..=47 => style.paper = Colour::Palette((code - 40) as u8),
            48 => style.paper = colour(part, &mut parts).unwrap_or(style.paper),
            49 => style.paper = Colour::Default,
            // The colour of the underline is not shown, but it is read: what follows it would
            // be taken for other codes.
            58 => _ = colour(part, &mut parts),
            90..=97 => style.ink = Colour::Palette((code - 90 + 8) as u8),
            100..=107 => style.paper = Colour::Palette((code - 100 + 8) as u8),
            _ => {}
        }
    }
    style
}

/// The looks a code turns on.
fn looks(code: u16) -> Looks {
    match code {
        1 => Looks::BOLD,
        2 => Looks::DIM,
        3 => Looks::ITALIC,
        4 | 21 => Looks::UNDERLINE,
        7 => Looks::INVERSE,
        8 => Looks::HIDDEN,
        _ => Looks::STRIKE,
    }
}

/// The colour after 38, 48 or 58: `5;n` from the palette or `2;r;g;b`, either also written
/// with colons, in one part.
fn colour(part: &[u16], parts: &mut ParamsIter<'_>) -> Option<Colour> {
    let byte = |number: u16| number.min(255) as u8;
    match part {
        [_, 5, index, ..] => return Some(Colour::Palette(byte(*index))),
        [_, 2, .., red, green, blue] => {
            return Some(Colour::Rgb(byte(*red), byte(*green), byte(*blue)));
        }
        [_] => {}
        _ => return None,
    }
    let mut next = || parts.next().and_then(|part| part.first()).copied();
    match next()? {
        5 => Some(Colour::Palette(byte(next()?))),
        2 => Some(Colour::Rgb(byte(next()?), byte(next()?), byte(next()?))),
        _ => None,
    }
}
