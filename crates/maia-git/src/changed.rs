//! Files that changed, in a commit, between two commits or in the work tree.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use crate::git::{Git, settled};
use crate::guard::split_at;
use crate::paths::{from_git, to_git};
use maia_base::names;

/// The names and counts of the largest commits there are.
const MOST_OUTPUT: usize = 64 << 20;

/// What happened to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    /// It is new.
    Added,
    /// Its contents or permissions changed.
    Modified,
    /// It is gone.
    Deleted,
    /// It has another name, and maybe other contents.
    Renamed,
    /// It is a copy of another.
    Copied,
    /// A file became a link or a submodule, or the other way round.
    TypeChanged,
    /// git doesn't know it.
    Untracked,
    /// A merge left it in conflict.
    Conflict,
}

impl Change {
    /// By the letter git uses.
    pub(crate) fn of_letter(letter: u8) -> Option<Self> {
        Some(match letter {
            b'A' => Self::Added,
            b'M' => Self::Modified,
            b'D' => Self::Deleted,
            b'R' => Self::Renamed,
            b'C' => Self::Copied,
            b'T' => Self::TypeChanged,
            b'?' => Self::Untracked,
            b'U' => Self::Conflict,
            _ => return None,
        })
    }
}

/// Lines added and removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    /// How many came.
    pub added: u32,
    /// How many went.
    pub removed: u32,
}

/// The most blocks that [`Lines::blocks`] gives.
pub const BLOCKS: u8 = 5;

impl Lines {
    /// How the change splits a row of [`BLOCKS`] small blocks: added and removed ones. A small
    /// change fills as many as it has lines, and a side that has any lines always gets one.
    pub fn blocks(self) -> (u8, u8) {
        let (added, all) = (
            u64::from(self.added),
            u64::from(self.added) + u64::from(self.removed),
        );
        let Some(blocks) = Some(all.min(u64::from(BLOCKS))).filter(|&n| n > 0) else {
            return (0, 0);
        };
        let mut green = (added * blocks + all / 2) / all;
        if added > 0 {
            green = green.max(1);
        }
        if self.removed > 0 {
            green = green.min(blocks - 1);
        }
        (green as u8, (blocks - green) as u8)
    }
}

/// A file that changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// What happened to it.
    pub change: Change,
    /// Where it is, from the top of the work tree. An untracked folder ends in a slash.
    pub path: PathBuf,
    /// The path it had, for one that was renamed or copied.
    pub from: Option<PathBuf>,
    /// How many lines; `None` for one that is not text, or was not counted.
    pub lines: Option<Lines>,
}

impl ChangedFile {
    /// Its path as it is shown.
    pub fn shown(&self) -> String {
        names::shown(&self.path)
    }

    /// What the mark beside it means, for a tip.
    pub fn explained(&self) -> String {
        let from = self.from.as_ref().map(names::shown);
        let word = match (self.change, from) {
            (Change::Renamed, Some(from)) => return format!("Renamed from {from}"),
            (Change::Copied, Some(from)) => return format!("Copied from {from}"),
            (Change::Added, _) => "Added",
            (Change::Deleted, _) => "Deleted",
            (Change::Renamed, None) => "Renamed",
            (Change::Copied, None) => "Copied",
            (Change::TypeChanged, _) => "Type changed (a file, a link or a submodule)",
            (Change::Untracked, _) => "Untracked",
            (Change::Conflict, _) => "Unmerged: staging marks it resolved",
            (Change::Modified, _) => "Modified",
        };
        word.into()
    }
}

/// The files that git's diff `command` finds, with their lines counted. Its first arguments
/// are given; the options for the output are added here.
pub(crate) fn files(git: &Git, command: &[&str]) -> io::Result<Vec<ChangedFile>> {
    let [name, rest @ ..] = command else {
        return Ok(Vec::new());
    };
    let options = [
        "-r",
        "-z",
        "-M",
        "--raw",
        "--numstat",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=dirty",
    ];
    let tool = git.look()?.most_output(MOST_OUTPUT);
    let tool = tool.arg(name).args(options).args(rest);
    Ok(parse(&settled(tool.run()?)?))
}

/// The output of `--raw --numstat -z`: first `:modes hashes letter NUL path NUL` for every
/// file, then `added TAB removed TAB path NUL`. One that was renamed has two paths.
fn parse(out: &[u8]) -> Vec<ChangedFile> {
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut counts: Vec<(&[u8], Option<Lines>)> = Vec::new();
    let mut pieces = out.split(|&byte| byte == 0);
    while let Some(piece) = pieces.next() {
        if piece.starts_with(b":") {
            let letter = piece.rsplit(|&b| b == b' ').next().unwrap_or_default();
            let (Some(first), Some(change)) = (
                pieces.next(),
                letter.first().and_then(|&letter| Change::of_letter(letter)),
            ) else {
                continue;
            };
            let moved = matches!(change, Change::Renamed | Change::Copied);
            let second = if moved { pieces.next() } else { None };
            // Unmerged files are listed twice.
            files.push(ChangedFile {
                change,
                path: from_git(second.unwrap_or(first)),
                from: second.map(|_| from_git(first)),
                lines: Some(Lines::default()),
            });
        } else if let Some((added, rest)) = split_at(piece, memchr::memchr(b'\t', piece))
            && let Some((removed, name)) = split_at(rest, memchr::memchr(b'\t', rest))
        {
            let number = |told: &[u8]| std::str::from_utf8(told).ok()?.parse().ok();
            let lines = number(added)
                .zip(number(removed))
                .map(|(added, removed)| Lines { added, removed });
            let name = if name.is_empty() {
                pieces.next();
                pieces.next().unwrap_or_default()
            } else {
                name
            };
            counts.push((name, lines));
        }
    }
    join(&mut files, &counts);
    files
}

/// Puts the counts to their files. Both lists are of one diff and in one order, but for files
/// that have no count.
fn join(files: &mut [ChangedFile], counts: &[(&[u8], Option<Lines>)]) {
    let mut by_path: Option<HashMap<&[u8], Option<Lines>>> = None;
    for (at, file) in files.iter_mut().enumerate() {
        let path = to_git(&file.path);
        file.lines = match counts.get(at) {
            Some((name, lines)) if **name == *path => *lines,
            _ => by_path
                .get_or_insert_with(|| counts.iter().copied().collect())
                .get(&*path)
                .copied()
                .unwrap_or(Some(Lines::default())),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_testkit::cases;

    #[test]
    fn files_get_their_counts_even_when_the_lists_differ() {
        let out = b":100644 100644 1 2 M\0a.txt\0:100644 100644 1 2 R090\0old\tname\0new\0\
                    :100644 000000 1 0 D\0gone\0:000000 160000 0 1 A\0part\0:000000 100644 0 1 A\0b.png\0\
                    3\t1\ta.txt\x002\t0\t\0old\tname\0new\0-\t-\tb.png\x000\t9\tgone\0";
        let files = parse(out);
        let lines = |added, removed| Some(Lines { added, removed });
        let short: Vec<_> = files
            .iter()
            .map(|f| (f.change, f.path.to_str().unwrap(), f.lines))
            .collect();
        assert_eq!(
            short,
            [
                (Change::Modified, "a.txt", lines(3, 1)),
                (Change::Renamed, "new", lines(2, 0)),
                (Change::Deleted, "gone", lines(0, 9)),
                (Change::Added, "part", lines(0, 0)),
                (Change::Added, "b.png", None),
            ]
        );
        assert_eq!(files[1].from.as_deref(), Some("old\tname".as_ref()));
        assert_eq!(files[1].explained(), "Renamed from old<U+0009>name");
    }

    #[test]
    fn blocks_show_both_sides_of_a_change() {
        let blocks = |added, removed| Lines { added, removed }.blocks();
        for (added, removed, expected) in [
            (0, 0, (0, 0)),
            (1, 0, (1, 0)),
            (1, 1, (1, 1)),
            (3, 0, (3, 0)),
            (1, 1000, (1, 4)),
            (1000, 1, (4, 1)),
            (50, 50, (3, 2)),
            (u32::MAX, u32::MAX, (3, 2)),
        ] {
            assert_eq!(blocks(added, removed), expected, "+{added} -{removed}");
        }
    }

    #[test]
    fn an_answer_that_came_to_harm_brings_nothing_down() {
        let out = b":100644 100644 1 2 M\0a.txt\0:100644 100644 1 2 R090\0old\0new\0\
                    3\t1\ta.txt\x002\t0\t\0old\0new\0-\t-\tb.png\0";
        cases(300, |dice| {
            for file in parse(&dice.damaged(out)) {
                file.explained();
                file.lines.map(Lines::blocks);
            }
        });
    }
}
