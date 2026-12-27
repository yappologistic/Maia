//! Unified diffs: what the files of a patch say, and how two files differ.

mod files;
#[cfg(test)]
mod tests;

use std::ops::Range;

use maia_base::say;

use crate::lines::Lines;

pub use files::{Refused, compare, title};

/// Lines that are kept of a diff.
pub const MOST_LINES: usize = 50_000;

/// What a line of a diff is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Which files it is about, or a message above it.
    Head,
    /// Where the lines below it are: `@@ -1,2 +1,3 @@`.
    Hunk,
    /// In both files.
    Same,
    /// Only in the old one.
    Removed,
    /// Only in the new one.
    Added,
    /// About the line before it: that it has no break at its end.
    Remark,
}

/// A line's kind, and its numbers in the two files; 0 where it is not in one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    kind: Kind,
    old: u32,
    new: u32,
}

/// A diff of any number of files.
#[derive(Clone, Debug, Default)]
pub struct Diff {
    text: Lines,
    lines: Vec<Line>,
    is_part: bool,
}

/// A row of a diff that is shown side by side. Lines are given by their place in the diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Goes across both sides.
    Heading(usize),
    /// The old line and the new one beside it. The same place twice for one that is in both.
    Lines(Option<usize>, Option<usize>),
}

impl Diff {
    /// Reads a diff, or a patch file with whatever else is in it.
    pub fn read(text: &str) -> Self {
        let end = memchr::memchr_iter(b'\n', text.as_bytes()).nth(MOST_LINES - 1);
        let end = end.map_or(text.len(), |at| at + 1);
        let mut hunk = Hunk::default();
        let mut shown = String::with_capacity(end);
        let mut lines = Vec::new();
        for line in text.get(..end).unwrap_or(text).split_terminator('\n') {
            let read = hunk.next(line);
            let line = match read.kind {
                // It may be all that changed.
                Kind::Added | Kind::Removed => line,
                _ => line.strip_suffix('\r').unwrap_or(line),
            };
            shown.push_str(&line.replace('\r', "\u{240d}"));
            shown.push('\n');
            lines.push(read);
        }
        Self {
            text: Lines::new(shown),
            lines,
            is_part: end < text.len(),
        }
    }

    /// Its lines, each with the sign it begins with. A carriage return shows as `␍`, unless
    /// it ends a line that did not change.
    pub fn text(&self) -> &Lines {
        &self.text
    }

    /// Whether there is no difference.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// What a line is.
    pub fn kind(&self, line: usize) -> Kind {
        self.lines.get(line).map_or(Kind::Head, |line| line.kind)
    }

    /// The numbers of a line in the old file and in the new one.
    pub fn numbers(&self, line: usize) -> (Option<u32>, Option<u32>) {
        let number = |number| Some(number).filter(|&number| number > 0);
        self.lines
            .get(line)
            .map_or((None, None), |line| (number(line.old), number(line.new)))
    }

    /// Lines added, and lines removed.
    pub fn counts(&self) -> (usize, usize) {
        let of = |kind| self.lines.iter().filter(|line| line.kind == kind).count();
        (of(Kind::Added), of(Kind::Removed))
    }

    /// Why not all of it is there, when it is not.
    pub fn note(&self) -> Option<String> {
        let most = say::number(MOST_LINES as u64);
        self.is_part
            .then(|| format!("The diff goes on past {most} lines"))
    }

    /// The diff side by side: a line that was removed is level with the one that came in its
    /// place.
    pub fn sides(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(self.lines.len());
        let (mut removed, mut added) = (0..0, 0..0);
        for (at, line) in self.lines.iter().enumerate() {
            match line.kind {
                Kind::Removed if added.is_empty() => {
                    removed = extended(&removed, at);
                    continue;
                }
                Kind::Added => {
                    added = extended(&added, at);
                    continue;
                }
                // It stands between the lines of a change.
                Kind::Remark => continue,
                _ => {}
            }
            self.pair(&mut rows, &mut removed, &mut added);
            match line.kind {
                Kind::Removed => removed = at..at + 1,
                Kind::Same => rows.push(Row::Lines(Some(at), Some(at))),
                _ => rows.push(Row::Heading(at)),
            }
        }
        self.pair(&mut rows, &mut removed, &mut added);
        rows
    }

    /// Puts the lines of one change side by side.
    fn pair(&self, rows: &mut Vec<Row>, removed: &mut Range<usize>, added: &mut Range<usize>) {
        let lines = |range: Range<usize>| range.filter(|&line| self.kind(line) != Kind::Remark);
        let mut old = lines(std::mem::take(removed));
        let mut new = lines(std::mem::take(added));
        loop {
            match (old.next(), new.next()) {
                (None, None) => return,
                (old, new) => rows.push(Row::Lines(old, new)),
            }
        }
    }
}

fn extended(range: &Range<usize>, to: usize) -> Range<usize> {
    if range.is_empty() {
        to..to + 1
    } else {
        range.start..to + 1
    }
}

/// The hunk that is read, by how many of its lines are still to come. That tells a removed line
/// `-- x` from the name of a file.
#[derive(Default)]
struct Hunk {
    old: u32,
    new: u32,
    old_left: u32,
    new_left: u32,
}

impl Hunk {
    fn next(&mut self, line: &str) -> Line {
        let head = |kind| Line {
            kind,
            old: 0,
            new: 0,
        };
        if line.starts_with('\\') {
            return head(Kind::Remark);
        }
        if self.old_left == 0 && self.new_left == 0 {
            let Some(hunk) = Self::begin(line) else {
                return head(Kind::Head);
            };
            *self = hunk;
            return head(Kind::Hunk);
        }
        let (kind, in_old, in_new) = match line.as_bytes().first() {
            Some(b'-') => (Kind::Removed, true, false),
            Some(b'+') => (Kind::Added, false, true),
            // Mail takes the space from the end of an empty line.
            Some(b' ') | None => (Kind::Same, true, true),
            // It is shorter than it says.
            Some(_) => {
                *self = Self::default();
                return self.next(line);
            }
        };
        let count = |is_in: bool, number: &mut u32, left: &mut u32| {
            if !is_in {
                return 0;
            }
            *left = left.saturating_sub(1);
            *number = number.saturating_add(1);
            *number - 1
        };
        Line {
            kind,
            old: count(in_old, &mut self.old, &mut self.old_left),
            new: count(in_new, &mut self.new, &mut self.new_left),
        }
    }

    /// Reads `@@ -12,5 +12,7 @@ fn name`.
    fn begin(line: &str) -> Option<Self> {
        let (old, rest) = line.strip_prefix("@@ -")?.split_once(" +")?;
        let (new, _) = rest.split_once(" @@")?;
        let numbers = |text: &str| -> Option<(u32, u32)> {
            let (start, count) = text.split_once(',').unwrap_or((text, "1"));
            Some((start.parse().ok()?, count.parse().ok()?))
        };
        let ((old, old_left), (new, new_left)) = (numbers(old)?, numbers(new)?);
        Some(Self {
            old,
            new,
            old_left,
            new_left,
        })
    }
}

/// Whether a file of this name is a diff.
pub fn is_diff(name: &str) -> bool {
    let (stem, extension) = name.rsplit_once('.').unwrap_or_default();
    let is = |known| extension.eq_ignore_ascii_case(known);
    !stem.is_empty() && (is("diff") || is("patch"))
}
