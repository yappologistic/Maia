//! One file's change: hunks and lines with their numbers, the part of a line that changed, and
//! patches made of what a person picked.

mod parse;
mod patch;
mod words;

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

pub use patch::{Direction, Patch};

/// The most that is read of a file's change.
pub(crate) const MOST: usize = 1 << 20;
/// Longer lines are cut where they are shown: minified code is one line of megabytes.
const LONGEST_SHOWN: usize = 2000;

/// How a line takes part in a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// On both sides.
    Same,
    /// Only in the old version.
    Removed,
    /// Only in the new version.
    Added,
}

/// A line of a change.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    /// How it takes part.
    pub kind: LineKind,
    /// Its number in the old version, from 1; 0 when it isn't there.
    pub old: u32,
    /// Its number in the new version, from 1; 0 when it isn't there.
    pub new: u32,
    /// Its bytes in the diff, without the sign and the line break.
    from: u32,
    to: u32,
    /// The line that it was changed into or from.
    mate: Option<u32>,
    /// The file ends with it, without a line break.
    unended: bool,
}

/// A run of changes with the lines around it.
#[derive(Clone, Debug)]
pub struct Hunk {
    /// Its lines, by their place in [`Diff::lines`].
    pub lines: Range<usize>,
    /// Where it starts in the old and in the new version.
    pub old_start: u32,
    /// See `old_start`.
    pub new_start: u32,
    /// What git writes after the numbers: the function it is in, mostly.
    pub heading: String,
    /// The lines above it that name the file, which make it a patch of its own. Empty when it
    /// can't be one.
    header: Range<u32>,
}

/// Why there are no lines to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nothing {
    /// The contents are not text.
    Binary,
    /// Only the permissions or the name changed.
    NoTextChanged,
    /// A file became a link, or the like.
    TypeChanged,
    /// An untracked folder: its files are not listed.
    Folder,
    /// A new file without contents.
    Empty,
    /// It can't be read, or is gone.
    Unreadable,
    /// It was in conflict and no longer is, but is not staged.
    Settled,
    /// The contents are too large.
    TooLarge,
    /// The first commit deletes it, which only a made up one does.
    DeletedHere,
}

impl fmt::Display for Nothing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Binary => "Binary file",
            Self::NoTextChanged => "No text changes",
            Self::TypeChanged => "Type changed",
            Self::Folder => "Untracked folder",
            Self::Empty => "Empty file",
            Self::Unreadable => "Can't read this file",
            Self::Settled => "No conflicts left: stage it to mark it resolved",
            Self::TooLarge => "Too large to show",
            Self::DeletedHere => "Deleted here",
        })
    }
}

/// The change of one file.
#[derive(Clone, Debug, Default)]
pub struct Diff {
    raw: Vec<u8>,
    lines: Vec<Line>,
    hunks: Vec<Hunk>,
    /// There is more than was read.
    pub is_cut: bool,
    /// Why there are no lines.
    pub nothing: Option<Nothing>,
}

/// A row of a change shown side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideRow {
    /// The heading of a hunk, by its place in [`Diff::hunks`].
    Hunk(usize),
    /// The old line and the new beside it, by their places in [`Diff::lines`]. The same place
    /// twice for one that did not change.
    Lines(Option<usize>, Option<usize>),
}

impl Diff {
    /// One without lines, and why.
    pub(crate) fn without_lines(why: Nothing) -> Self {
        Self {
            nothing: Some(why),
            ..Self::default()
        }
    }

    /// The hunks, in order.
    pub fn hunks(&self) -> &[Hunk] {
        &self.hunks
    }

    /// The lines of all hunks, in order.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// A line as it is shown: tabs as four spaces, without what is past any screen. A line that
    /// ends the way Windows writes it says so where it changed.
    pub fn text(&self, line: usize) -> Cow<'_, str> {
        let Some(line) = self.lines.get(line) else {
            return Cow::Borrowed("");
        };
        let raw = self.raw.get(line.from as usize..line.to as usize);
        let raw = raw.unwrap_or_default();
        let (raw, returns) = match raw.strip_suffix(b"\r") {
            Some(rest) => (rest, line.kind != LineKind::Same),
            None => (raw, false),
        };
        let shown = shown(raw);
        if returns { shown + "\u{240d}" } else { shown }
    }

    /// The parts of a changed line that differ from the line it was, or became, as ranges of
    /// [`Self::text`]. Empty for a line without a counterpart, and for one that has next to
    /// nothing in common with it: there the whole line is the change.
    pub fn changed(&self, line: usize) -> Vec<Range<usize>> {
        let mate = self.lines.get(line).and_then(|line| line.mate);
        let Some(mate) = mate else {
            return Vec::new();
        };
        words::changed(&self.text(line), &self.text(mate as usize))
    }

    /// Lines added and removed, as far as they were read.
    pub fn counts(&self) -> (usize, usize) {
        let of = |kind| self.lines.iter().filter(|line| line.kind == kind).count();
        (of(LineKind::Added), of(LineKind::Removed))
    }

    /// The change side by side, a changed line level with what replaced it.
    pub fn sides(&self) -> Vec<SideRow> {
        let mut rows = Vec::with_capacity(self.lines.len() + self.hunks.len());
        for (at, hunk) in self.hunks.iter().enumerate() {
            rows.push(SideRow::Hunk(at));
            for at in hunk.lines.clone() {
                let Some(line) = self.lines.get(at) else {
                    continue;
                };
                rows.extend(match (line.kind, line.mate) {
                    (LineKind::Same, _) => Some(SideRow::Lines(Some(at), Some(at))),
                    (LineKind::Removed, mate) => {
                        Some(SideRow::Lines(Some(at), mate.map(|mate| mate as usize)))
                    }
                    (LineKind::Added, None) => Some(SideRow::Lines(None, Some(at))),
                    // Beside the one it replaced.
                    (LineKind::Added, Some(_)) => None,
                });
            }
        }
        rows
    }
}

/// Bytes of a line as they are shown. What only turns the direction of text is named, as it can
/// have code read as other code than it is.
pub(crate) fn shown(raw: &[u8]) -> Cow<'_, str> {
    let turns = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text = match String::from_utf8_lossy(raw) {
        // All of them begin with this byte, and nearly no line has it.
        text if memchr::memchr(0xe2, raw).is_some() && text.contains(turns) => {
            let named = |c: char| match c {
                c if turns(c) => format!("<U+{:X}>", u32::from(c)),
                c => c.to_string(),
            };
            Cow::Owned(text.chars().map(named).collect())
        }
        text => text,
    };
    if text.len() > LONGEST_SHOWN {
        let start = text.get(..text.floor_char_boundary(LONGEST_SHOWN));
        return Cow::Owned(start.unwrap_or_default().replace('\t', "    ") + "\u{2026}");
    }
    if text.contains('\t') {
        return Cow::Owned(text.replace('\t', "    "));
    }
    text
}

/// Whether bytes look like text, from their beginning.
pub(crate) fn is_text(bytes: &[u8]) -> bool {
    const SNIFFED: usize = 8 << 10;
    !bytes.get(..SNIFFED).unwrap_or(bytes).contains(&0)
}

#[cfg(test)]
mod tests;
