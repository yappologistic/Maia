//! Text picked out with the mouse or the keyboard, in anything that is shown as lines.

use std::borrow::Cow;
use std::ops::Range;

use maia_base::say;

/// A place in lines of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    /// The line, counted from 0.
    pub line: usize,
    /// The byte in it.
    pub byte: usize,
}

impl Place {
    /// Past everything there is: where "Select All" ends.
    pub const END: Self = Self::new(usize::MAX, usize::MAX);

    /// Byte `byte` of line `line`.
    pub const fn new(line: usize, byte: usize) -> Self {
        Self { line, byte }
    }
}

/// From where it began to where it was taken, in either direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Where it began.
    pub anchor: Place,
    /// The end that moves.
    pub head: Place,
}

/// The part of one line that is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its bytes.
    pub bytes: Range<usize>,
    /// The selection goes on into the next line.
    pub goes_on: bool,
}

impl Selection {
    /// Everything there is.
    pub const ALL: Self = Self::new(Place::new(0, 0), Place::END);

    /// From `anchor` to `head`.
    pub const fn new(anchor: Place, head: Place) -> Self {
        Self { anchor, head }
    }

    /// Its first and its last place.
    pub fn ends(&self) -> (Place, Place) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    /// Nothing lies between its ends.
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// What of line `line`, which is `length` bytes long, is selected.
    pub fn on_line(&self, line: usize, length: usize) -> Option<Part> {
        let (first, last) = self.ends();
        if self.is_empty() || line < first.line || line > last.line {
            return None;
        }
        let start = if line == first.line { first.byte } else { 0 };
        let goes_on = line < last.line;
        let end = if goes_on { length } else { last.byte };
        let bytes = start.min(length)..end.min(length);
        (goes_on || !bytes.is_empty()).then_some(Part { bytes, goes_on })
    }

    /// The selected text of `count` lines, asking `text` for each that is touched.
    pub fn text<'a>(&self, count: usize, text: impl Fn(usize) -> Cow<'a, str>) -> String {
        let (first, last) = self.ends();
        let mut out = String::new();
        for line in first.line..count.min(last.line.saturating_add(1)) {
            let text = text(line);
            let Some(part) = self.on_line(line, text.len()) else {
                continue;
            };
            out.push_str(text.get(part.bytes).unwrap_or_default());
            // The last line there is has no break after it.
            if part.goes_on && line + 1 < count {
                out.push('\n');
            }
        }
        out
    }
}

/// What was copied, in a few words.
pub fn copied(text: &str) -> String {
    let lines = text.lines().count();
    let characters = text.chars().count();
    match (lines, characters) {
        (2.., _) => format!("Copied {} lines", say::number(lines as u64)),
        (_, ..=40) => format!("Copied “{}”", text.trim_end_matches('\n')),
        _ => format!("Copied {} characters", say::number(characters as u64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_over_lines_takes_their_breaks() {
        let lines = ["one two", "", "three"];
        let text = |selection: Selection| selection.text(3, |line| lines[line].into());
        let place = Place::new;
        let backwards = Selection::new(place(2, 2), place(0, 4));
        assert_eq!(text(backwards), "two\n\nth");
        assert_eq!(text(Selection::ALL), "one two\n\nthree");
        assert_eq!(text(Selection::new(place(0, 7), place(1, 0))), "\n");
        assert_eq!(text(Selection::new(place(1, 0), place(1, 0))), "");
        let part = |line, length| backwards.on_line(line, length);
        assert_eq!(
            part(0, 7),
            Some(Part {
                bytes: 4..7,
                goes_on: true
            })
        );
        assert_eq!(
            part(2, 5),
            Some(Part {
                bytes: 0..2,
                goes_on: false
            })
        );
        assert_eq!(part(3, 5), None);
    }

    #[test]
    fn what_was_copied_is_said_shortly() {
        assert_eq!(copied("a word\n"), "Copied “a word”");
        assert_eq!(copied("a\nb\n"), "Copied 2 lines");
        assert_eq!(copied(&"x".repeat(1234)), "Copied 1,234 characters");
    }
}
