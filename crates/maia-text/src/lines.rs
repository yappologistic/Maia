//! Text as numbered lines: one string and where each line begins in it.

use std::borrow::Cow;
use std::ops::Range;

use maia_base::text::{columns, named, turns};

use crate::select::Selection;

/// Columns from one stop of the tab character to the next.
const TAB: usize = 4;
/// Bytes shown of a line. Longer ones are data, and nobody reads to their end; copying still
/// takes all of it.
const SHOWN: usize = 2000;

/// Lines of text, without their breaks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    text: String,
    /// Where each line begins.
    starts: Vec<u32>,
    /// The last break was a carriage return. A line feed after it belongs to that.
    ends_in_return: bool,
}

impl Lines {
    /// The lines of `text`, whichever way they are broken: as on Unix, Windows or the old Mac.
    pub fn new(text: impl Into<String>) -> Self {
        let mut lines = Self::default();
        let text = text.into();
        if memchr::memchr(b'\r', text.as_bytes()).is_some() {
            lines.append(&text);
        } else {
            lines.starts = starts(&text, 0);
            lines.text = text;
        }
        lines
    }

    /// Adds text at the end; the last line goes on if it had no break.
    pub fn append(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let from = self.text.len();
        let is_new = self.text.is_empty() || self.text.ends_with('\n');
        let is_split = self.ends_in_return && text.starts_with('\n');
        let mut rest = text.get(usize::from(is_split)..).unwrap_or_default();
        self.ends_in_return = text.ends_with('\r');
        while let Some(at) = memchr::memchr(b'\r', rest.as_bytes()) {
            let (line, after) = rest.split_at(at);
            self.text.push_str(line);
            self.text.push('\n');
            rest = after
                .strip_prefix("\r\n")
                .or(after.get(1..))
                .unwrap_or_default();
        }
        self.text.push_str(rest);
        let added = starts(self.text.get(from..).unwrap_or_default(), from);
        self.starts
            .extend(added.into_iter().skip(usize::from(!is_new)));
    }

    /// Forgets the first `count` lines.
    pub fn drop_first(&mut self, count: usize) {
        let cut = self.starts.get(count).copied();
        let cut = cut.unwrap_or(self.text.len() as u32);
        self.text.drain(..cut as usize);
        self.starts.drain(..count.min(self.starts.len()));
        for start in &mut self.starts {
            *start -= cut;
        }
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// All of them, with `\n` between them.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The bytes of a line in [`text`](Self::text).
    pub fn range(&self, line: usize) -> Range<usize> {
        let start_of = |line: usize| self.starts.get(line).map(|&start| start as usize);
        let Some(start) = start_of(line) else {
            return self.text.len()..self.text.len();
        };
        let end = start_of(line + 1).map(|next| next - 1);
        start..end.unwrap_or_else(|| {
            let is_broken = self.text.ends_with('\n') && self.text.len() > start;
            self.text.len() - usize::from(is_broken)
        })
    }

    /// A line; nothing past the last.
    pub fn line(&self, line: usize) -> &str {
        self.text.get(self.range(line)).unwrap_or_default()
    }

    /// Every line.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> {
        (0..self.len()).map(|line| self.line(line))
    }

    /// The line that a byte of [`text`](Self::text) is in.
    pub fn line_at(&self, byte: usize) -> usize {
        let after = self.starts.partition_point(|&start| start as usize <= byte);
        after.saturating_sub(1)
    }

    /// The selected text, as the file has it.
    pub fn selected(&self, selection: &Selection) -> String {
        selection.text(self.len(), |line| Cow::Borrowed(self.line(line)))
    }
}

fn starts(text: &str, offset: usize) -> Vec<u32> {
    if text.is_empty() {
        return Vec::new();
    }
    let breaks = memchr::memchr_iter(b'\n', text.as_bytes());
    let after = breaks.map(|at| at + 1).filter(|&at| at < text.len());
    std::iter::once(0)
        .chain(after)
        .map(|start| (offset + start) as u32)
        .collect()
}

/// Whether a character is not shown as itself.
fn is_replaced(character: char) -> bool {
    character == '\t' || turns(character)
}

/// A line as it is shown: tabs as spaces up to their next stop, what turns the direction of text by
/// its name, and cut where it gets endless.
pub fn shown(line: &str) -> Cow<'_, str> {
    let cut = line.floor_char_boundary(SHOWN);
    let kept = line.get(..cut).unwrap_or(line);
    if kept.len() == line.len() && !kept.contains(is_replaced) {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(kept.len() + 16);
    walk(kept, |_, column, character| {
        match character {
            '\t' => out.extend(std::iter::repeat_n(' ', TAB - column % TAB)),
            _ if turns(character) => out.push_str(&named(character)),
            _ => out.push(character),
        }
        true
    });
    if kept.len() < line.len() {
        out.push('…');
    }
    Cow::Owned(out)
}

/// The same for several bytes of one line, asked for from first to last. It goes through the line
/// once, however many they are.
pub struct ShownBytes<'a> {
    letters: std::str::CharIndices<'a>,
    column: usize,
    out: usize,
}

impl<'a> ShownBytes<'a> {
    /// Of this line.
    pub fn new(line: &'a str) -> Self {
        Self {
            letters: line.char_indices(),
            column: 0,
            out: 0,
        }
    }

    /// Where byte `at` is, which must not be before the one that was asked for last.
    pub fn at(&mut self, at: usize) -> usize {
        while self.letters.offset() < at
            && let Some((_, character)) = self.letters.next()
        {
            let (bytes, wide) = room(self.column, character);
            self.out += bytes;
            self.column += wide;
        }
        self.out
    }
}

/// The byte of a line that is at byte `at` of it as it is [`shown`].
pub fn real_byte(line: &str, at: usize) -> usize {
    let (mut passed, mut out) = (0, 0);
    walk(line, |byte, column, character| {
        let next = passed + room(column, character).0;
        if next > at {
            return false;
        }
        passed = next;
        out = byte + character.len_utf8();
        true
    });
    out
}

/// The bytes and the columns that a character takes when it is shown at a column.
fn room(column: usize, character: char) -> (usize, usize) {
    let plain = |long: usize| (long, long);
    match character {
        '\t' => plain(TAB - column % TAB),
        _ if turns(character) => plain(named(character).len()),
        _ => (character.len_utf8(), columns(character)),
    }
}

/// Calls `each` with the byte, the column and the character, until it says that is enough.
fn walk(line: &str, mut each: impl FnMut(usize, usize, char) -> bool) {
    let mut column = 0;
    for (byte, character) in line.char_indices() {
        if !each(byte, column, character) {
            return;
        }
        column += room(column, character).1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::select::Place;

    fn all(lines: &Lines) -> Vec<&str> {
        lines.iter().collect()
    }

    #[test]
    fn lines_are_broken_in_every_way() {
        let lines = Lines::new("a\r\nb\n\rc\r\n");
        assert_eq!(all(&lines), ["a", "b", "", "c"]);
        assert_eq!(lines.text(), "a\nb\n\nc\n");
        assert_eq!(all(&Lines::new("")), [""; 0]);
        assert_eq!(all(&Lines::new("\n")), [""]);
        assert_eq!(all(&Lines::new("a\n\n")), ["a", ""]);
        assert_eq!(
            [
                lines.line_at(0),
                lines.line_at(1),
                lines.line_at(2),
                lines.line_at(99)
            ],
            [0, 0, 1, 3]
        );
        assert_eq!(lines.line(9), "");
    }

    #[test]
    fn lines_come_and_go() {
        let mut lines = Lines::new("one\ntw");
        lines.append("");
        lines.append("o\nthree\r\nfo");
        assert_eq!(all(&lines), ["one", "two", "three", "fo"]);
        lines.append("ur\r");
        lines.append("");
        lines.append("\n");
        lines.append("five\n");
        assert_eq!(all(&lines), ["one", "two", "three", "four", "five"]);
        lines.drop_first(2);
        assert_eq!(all(&lines), ["three", "four", "five"]);
        lines.append("six");
        assert_eq!(lines.line(3), "six");
        lines.append("\n");
        assert_eq!(lines.len(), 4);
        lines.drop_first(9);
        assert!(lines.is_empty() && lines.text().is_empty());
        lines.append("again");
        assert_eq!(all(&lines), ["again"]);
    }

    #[test]
    fn tabs_go_to_their_stops() {
        let line = "a\t漢\té\t|";
        assert_eq!(shown(line), "a   漢  é   |");
        assert!(matches!(shown("plain"), Cow::Borrowed(_)));
        let shown = shown(line);
        for (byte, character) in line.char_indices().filter(|(_, c)| *c != '\t') {
            let there = ShownBytes::new(line).at(byte);
            assert!(shown.get(there..).unwrap().starts_with(character));
            assert_eq!(real_byte(line, there), byte);
        }
        assert_eq!(real_byte(line, 2), 1, "inside a tab is before it");
        assert_eq!(real_byte(line, 999), line.len());
        assert_eq!(ShownBytes::new(line).at(999), shown.len());
    }

    #[test]
    fn what_turns_the_text_around_is_named() {
        let line = "if a {\u{202e}\t}";
        assert_eq!(shown(line), "if a {<U+202E>  }");
        let end = ShownBytes::new(line).at(line.len() - 1);
        assert_eq!(shown(line).get(end..), Some("}"));
        assert_eq!(real_byte(line, end), line.len() - 1);
        let hebrew = "\u{5d0}\u{5d1}";
        assert_eq!(shown(hebrew), hebrew, "its letters do so by themselves");
    }

    #[test]
    fn an_endless_line_is_cut_only_when_shown() {
        let lines = Lines::new("é".repeat(5000));
        let shown = shown(lines.line(0));
        assert!(shown.len() == SHOWN + 3 && shown.ends_with('…'));
        assert_eq!(lines.selected(&Selection::ALL).len(), 10_000);
        let part = Selection::new(Place::new(0, 2), Place::new(0, 6));
        assert_eq!(lines.selected(&part), "éé");
    }
}
