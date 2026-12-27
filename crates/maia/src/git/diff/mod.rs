//! The change of one file as it is shown: its lines in one column or side by side, a picture
//! before and after, or why there is nothing to see.

mod draw;

use std::io;
use std::path::Path;

use maia_base::say;
use maia_git::Repository;
use maia_git::changed::ChangedFile;
use maia_git::commit::{Between, Version, file_diff, is_picture, picture};
use maia_git::diff::{Diff, LineKind, SideRow};
use rune::Pixels;

pub use draw::{DIGIT, Draw, HIGH, LETTER, across, note, number, pictures, shifted};

use super::code::{self, Tint};

/// The longest side of a picture as it is kept: more than the largest place it is shown at.
const SHARP: u32 = 2_048;

/// A row of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The heading of a hunk.
    Hunk(usize),
    /// A line in one column.
    Line(usize),
    /// A line on the left and one on the right.
    Pair(Option<usize>, Option<usize>),
}

/// How the lines of a change lie.
#[derive(Debug, Default)]
pub struct Laid {
    /// The rows in order.
    pub rows: Vec<Row>,
    /// Whether they are side by side.
    pub is_side: bool,
    /// How many letters the longest line has, some more than are ever shown left out.
    pub widest: usize,
    /// How many digits the highest number of a line has.
    digits: usize,
    tints: Vec<Vec<Tint>>,
}

impl Laid {
    /// Lays out `diff`, the change of the file at `path`.
    pub fn new(diff: &Diff, path: &Path, is_side: bool) -> Self {
        let widest = (0..diff.lines().len()).map(|line| diff.text(line).chars().count());
        let highest = diff.lines().iter().map(|line| line.old.max(line.new));
        let mut laid = Self {
            rows: Vec::new(),
            is_side,
            widest: widest.max().unwrap_or(0),
            digits: digits(highest.max().unwrap_or(0)),
            tints: tints(diff, path),
        };
        laid.turn(diff, is_side);
        laid
    }

    /// Lays the lines side by side, or in one column.
    pub fn turn(&mut self, diff: &Diff, is_side: bool) {
        self.is_side = is_side;
        self.rows = if is_side {
            let rows = diff.sides().into_iter();
            rows.map(|row| match row {
                SideRow::Hunk(at) => Row::Hunk(at),
                SideRow::Lines(old, new) => Row::Pair(old, new),
            })
            .collect()
        } else {
            let hunks = diff.hunks().iter().enumerate();
            hunks
                .flat_map(|(at, hunk)| {
                    let lines = hunk.lines.clone().map(Row::Line);
                    std::iter::once(Row::Hunk(at)).chain(lines)
                })
                .collect()
        };
    }
}

/// How many digits `number` has.
pub fn digits(number: u32) -> usize {
    number.max(1).ilog10() as usize + 1
}

/// The lines before and after are different texts, so each is read on its own: a comment that
/// was opened in one is not open in the other.
fn tints(diff: &Diff, path: &Path) -> Vec<Vec<Tint>> {
    let of = |without: LineKind| {
        let lines = diff.lines().iter().enumerate();
        let kept: Vec<usize> = lines
            .filter(|(_, line)| line.kind != without)
            .map(|(at, _)| at)
            .collect();
        let tints = code::tints(path, kept.iter().map(|&at| diff.text(at)));
        kept.into_iter().zip(tints)
    };
    let new = of(LineKind::Removed);
    if new.len() == 0 && diff.lines().iter().all(|line| line.kind == LineKind::Added) {
        return Vec::new();
    }
    let mut all = vec![Vec::new(); diff.lines().len()];
    for (at, tints) in of(LineKind::Added).chain(new) {
        if let Some(place) = all.get_mut(at) {
            *place = tints;
        }
    }
    all
}

/// A picture of one version of a file.
#[derive(Clone)]
pub struct Shot {
    /// It, ready to be drawn.
    pub pixels: Pixels,
    /// Its size, which `pixels` may be smaller than.
    pub size: [u32; 2],
    /// The size of its file.
    pub bytes: usize,
}

impl Shot {
    /// Reads a picture from the bytes of its file.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        let picture = maia_media::picture::decode(bytes, SHARP)?;
        Some(Self {
            pixels: super::faces::pixels(&picture.pixels),
            size: picture.size,
            bytes: bytes.len(),
        })
    }
}

/// The change of a file, as far as it can be shown.
pub enum Seen {
    /// Its lines.
    Lines(Diff, Laid),
    /// The picture before and after.
    Pictures([Option<Shot>; 2]),
    /// There is nothing to see, for this reason.
    Nothing(String),
}

impl Seen {
    /// What `diff` comes to.
    pub fn lines(diff: Diff, path: &Path, is_side: bool) -> Self {
        if let Some(nothing) = diff.nothing {
            return Self::Nothing(nothing.to_string());
        }
        let laid = Laid::new(&diff, path, is_side);
        Self::Lines(diff, laid)
    }

    /// Reads the change of `file` between two commits. Runs git, so not for the window's thread.
    pub fn read(of: &Repository, between: &Between, file: &ChangedFile, is_side: bool) -> Self {
        let read = || -> io::Result<Self> {
            if is_picture(&file.path) {
                let version = |version| -> io::Result<Option<Shot>> {
                    let bytes = picture(of, between, file, version)?;
                    Ok(bytes.as_deref().and_then(Shot::of))
                };
                let both = [version(Version::Old)?, version(Version::New)?];
                if both.iter().any(Option::is_some) {
                    return Ok(Self::Pictures(both));
                }
            }
            let diff = file_diff(of, between, file)?;
            Ok(Self::lines(diff, &file.path, is_side))
        };
        read().unwrap_or_else(|error| Self::Nothing(say::error(&error)))
    }

    /// How many rows it takes.
    pub fn rows(&self) -> usize {
        match self {
            Self::Lines(diff, laid) => laid.rows.len() + usize::from(diff.is_cut),
            Self::Pictures(_) | Self::Nothing(_) => 1,
        }
    }

    /// Lays its lines side by side or not. True when that is new.
    pub fn turn(&mut self, is_side: bool) -> bool {
        match self {
            Self::Lines(diff, laid) if laid.is_side != is_side => {
                laid.turn(diff, is_side);
                true
            }
            _ => false,
        }
    }
}
