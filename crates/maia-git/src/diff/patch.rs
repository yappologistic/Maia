//! Patches made of a hunk, or of some of its lines, for the index to take or give back.

use std::ops::Range;

use super::{Diff, Line, LineKind};

/// Which way a patch goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Direction {
    /// From the files into the index.
    Stage,
    /// Out of the index again. The change stays in the files.
    Unstage,
}

/// A part of a file's change that can be staged or unstaged alone. Made from a diff that was
/// shown, so git refuses it if the file has changed there since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub(crate) bytes: Vec<u8>,
    pub(crate) direction: Direction,
    /// Changed lines in it; `None` for a whole hunk.
    pub(crate) lines: Option<usize>,
}

/// A line of the patch in the making.
struct Piece<'a> {
    sign: u8,
    text: &'a [u8],
    unended: bool,
}

impl Diff {
    /// The patch for a whole hunk. `None` when it can't be applied alone: the diff was cut in
    /// it, or the file is new to git, renamed or in conflict and only goes as a whole.
    pub(crate) fn patch(&self, hunk: usize, direction: Direction) -> Option<Patch> {
        let lines = self.hunks.get(hunk)?.lines.clone();
        self.make(hunk, direction, |_| true)
            .map(|bytes| Patch {
                bytes,
                direction,
                lines: None,
            })
            .filter(|_| !lines.is_empty())
    }

    /// Whether some lines of a hunk can go alone. Those of a file that is added or deleted
    /// can't: it goes as a whole.
    pub(crate) fn splits(&self, hunk: usize) -> bool {
        self.header_of(hunk).is_some_and(|header| {
            !header
                .split(|&b| b == b'\n')
                .any(|line| line.starts_with(b"new file ") || line.starts_with(b"deleted file "))
        })
    }

    /// The patch for the lines in `picked`, by their place in [`Diff::lines`]; places of lines
    /// that did not change are passed over. What is left out stays as the index has it: a line
    /// the index holds becomes one of those around the change, one it doesn't is dropped.
    /// `None` when nothing that can go is picked.
    pub(crate) fn patch_of_lines(
        &self,
        hunk: usize,
        picked: &[usize],
        direction: Direction,
    ) -> Option<Patch> {
        let within = self.hunks.get(hunk)?.lines.clone();
        let is_picked = |at: usize| picked.contains(&at);
        let count = within
            .filter(|&at| is_picked(at) && self.lines.get(at).is_some_and(Line::is_change))
            .count();
        if count == 0 || !self.splits(hunk) {
            return None;
        }
        Some(Patch {
            bytes: self.make(hunk, direction, is_picked)?,
            direction,
            lines: Some(count),
        })
    }

    fn header_of(&self, hunk: usize) -> Option<&[u8]> {
        let Range { start, end } = self.hunks.get(hunk)?.header;
        let header = self.raw.get(start as usize..end as usize)?;
        (!header.is_empty()).then_some(header)
    }

    fn make(
        &self,
        hunk: usize,
        direction: Direction,
        is_picked: impl Fn(usize) -> bool,
    ) -> Option<Vec<u8>> {
        let header = self.header_of(hunk)?;
        let hunk = self.hunks.get(hunk)?;
        // A patch is taken out backwards, so then its new side is what the index has.
        let held = match direction {
            Direction::Stage => LineKind::Removed,
            Direction::Unstage => LineKind::Added,
        };
        let mut pieces = Vec::with_capacity(hunk.lines.len());
        for at in hunk.lines.clone() {
            let line = self.lines.get(at)?;
            let sign = match line.kind {
                LineKind::Same => b' ',
                LineKind::Removed if is_picked(at) => b'-',
                LineKind::Added if is_picked(at) => b'+',
                kind if kind == held => b' ',
                _ => continue,
            };
            pieces.push(Piece {
                sign,
                text: self.raw.get(line.from as usize..line.to as usize)?,
                unended: line.unended,
            });
        }
        let count = |other| pieces.iter().filter(|piece| piece.sign != other).count();
        let (old, new) = (count(b'+'), count(b'-'));
        let mut patch = header.to_vec();
        let numbers = format!(
            "@@ -{},{old} +{},{new} @@\n",
            hunk.old_start, hunk.new_start
        );
        patch.extend_from_slice(numbers.as_bytes());
        write(&pieces, &mut patch);
        Some(patch)
    }
}

impl Line {
    /// Whether it was added or removed.
    pub fn is_change(&self) -> bool {
        self.kind != LineKind::Same
    }
}

/// Writes the lines. Only the last one of a side can lack its line break: when lines that were
/// left out end up before others, theirs has to be given back.
fn write(pieces: &[Piece<'_>], patch: &mut Vec<u8>) {
    let last = |other| pieces.iter().rposition(|piece| piece.sign != other);
    let (last_old, last_new) = (last(b'+'), last(b'-'));
    let mut line = |sign, text: &[u8], unended| {
        patch.push(sign);
        patch.extend_from_slice(text);
        patch.push(b'\n');
        if unended {
            patch.extend_from_slice(b"\\ No newline at end of file\n");
        }
    };
    for (at, piece) in pieces.iter().enumerate() {
        let ends_old = piece.unended && last_old == Some(at);
        let ends_new = piece.unended && last_new == Some(at);
        match piece.sign {
            b' ' if ends_old != ends_new => {
                line(b'-', piece.text, ends_old);
                line(b'+', piece.text, ends_new);
            }
            b'+' => line(b'+', piece.text, ends_new),
            sign => line(sign, piece.text, ends_old),
        }
    }
}
