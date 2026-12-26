//! The places in a file where two sides disagree, and settling them one at a time.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;

use maia_base::files::{read_start, write_whole};

use super::Refused;
use crate::git::{Change, Git, Hooks, said, settled};
use crate::repository::{Repository, odd};

/// Larger files are left to an editor.
const LARGEST: u64 = 64 << 20;
/// Letters of a side's name that a button has room for.
const LONGEST_LABEL: usize = 16;

/// One place where the two sides of a file disagree, between git's markers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// What git calls the side that was there: "HEAD".
    pub ours: String,
    /// What git calls the side that came: a branch, or a commit.
    pub theirs: String,
    /// The lines of each.
    pub our_lines: Vec<String>,
    /// See `our_lines`.
    pub their_lines: Vec<String>,
    /// The line of the file it starts at, from 1.
    pub line: usize,
}

impl Conflict {
    /// What to call a side on a button: "HEAD", "topic", "1a2b3c4". Both have no name.
    pub fn label(&self, side: Side) -> String {
        let (name, else_named) = match side {
            Side::Ours => (&self.ours, "Ours"),
            Side::Theirs => (&self.theirs, "Theirs"),
            Side::Both => return "Both".into(),
        };
        // A commit's name comes with its subject.
        let name = name.split_whitespace().next().unwrap_or(else_named);
        let name = super::short(name);
        if name.chars().count() > LONGEST_LABEL {
            let start: String = name.chars().take(LONGEST_LABEL - 1).collect();
            start + "\u{2026}"
        } else {
            name.to_owned()
        }
    }
}

/// Which side to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// What was there.
    Ours,
    /// What came.
    Theirs,
    /// What was there, then what came.
    Both,
}

/// Where the parts of a conflict are in the file's bytes.
#[derive(Debug)]
struct Place {
    all: Range<usize>,
    ours: Range<usize>,
    theirs: Range<usize>,
    line: usize,
}

/// The rest of a marker's line, when `line` is one.
fn marker<'a>(line: &'a [u8], sign: &[u8]) -> Option<&'a [u8]> {
    let rest = line.strip_prefix(sign)?;
    (rest.is_empty() || rest.starts_with(b" ")).then(|| rest.trim_ascii())
}

/// Finds the conflicts. A section with the common version, which the diff3 style adds, is read
/// past. One that is never closed is none.
fn places(text: &[u8]) -> Vec<Place> {
    enum Part {
        Outside,
        Ours,
        Common,
        Theirs,
    }
    let mut found = Vec::new();
    let mut part = Part::Outside;
    let mut now = Place {
        all: 0..0,
        ours: 0..0,
        theirs: 0..0,
        line: 0,
    };
    let mut end = 0;
    for (number, whole) in text.split_inclusive(|&byte| byte == b'\n').enumerate() {
        let start = end;
        end += whole.len();
        let line = whole.trim_ascii_end();
        match part {
            Part::Outside if marker(line, b"<<<<<<<").is_some() => {
                now = Place {
                    all: start..end,
                    ours: end..end,
                    theirs: end..end,
                    line: number + 1,
                };
                part = Part::Ours;
            }
            Part::Ours if marker(line, b"|||||||").is_some() => part = Part::Common,
            Part::Ours | Part::Common if line == b"=======" => {
                now.theirs = end..end;
                part = Part::Theirs;
            }
            Part::Theirs if marker(line, b">>>>>>>").is_some() => {
                now.all.end = end;
                part = Part::Outside;
                found.push(std::mem::replace(
                    &mut now,
                    Place {
                        all: 0..0,
                        ours: 0..0,
                        theirs: 0..0,
                        line: 0,
                    },
                ));
            }
            Part::Ours => now.ours.end = end,
            Part::Theirs => now.theirs.end = end,
            Part::Outside | Part::Common => {}
        }
    }
    found
}

/// The conflicts in a file's contents, in order.
pub(crate) fn conflicts(text: &[u8]) -> Vec<Conflict> {
    let part = |range: &Range<usize>| text.get(range.clone()).unwrap_or_default();
    let lines = |range: &Range<usize>| {
        let lines = part(range).split_inclusive(|&byte| byte == b'\n');
        lines
            .map(|line| {
                let line = line.strip_suffix(b"\n").unwrap_or(line);
                crate::diff::shown(line.strip_suffix(b"\r").unwrap_or(line)).into_owned()
            })
            .collect()
    };
    let name = |line: Option<&[u8]>, sign: &[u8]| {
        let name = line.and_then(|line| marker(line.trim_ascii_end(), sign));
        crate::diff::shown(name.unwrap_or_default()).into_owned()
    };
    let conflict = |place: &Place| {
        let all = part(&place.all).trim_ascii_end();
        let mut marks = all.split(|&byte| byte == b'\n');
        Conflict {
            ours: name(marks.next(), b"<<<<<<<"),
            theirs: name(marks.next_back(), b">>>>>>>"),
            our_lines: lines(&place.ours),
            their_lines: lines(&place.theirs),
            line: place.line,
        }
    };
    places(text).iter().map(conflict).collect()
}

/// The contents with one conflict settled, by its place from 0; the others stay.
fn resolve(text: &[u8], at: usize, side: Side) -> Option<Vec<u8>> {
    let place = places(text).into_iter().nth(at)?;
    let part = |range: Range<usize>| text.get(range).unwrap_or_default();
    let kept = match side {
        Side::Ours => vec![part(place.ours)],
        Side::Theirs => vec![part(place.theirs)],
        Side::Both => vec![part(place.ours), part(place.theirs)],
    };
    let mut all = part(0..place.all.start).to_vec();
    all.extend(kept.into_iter().flatten());
    all.extend_from_slice(part(place.all.end..text.len()));
    Some(all)
}

/// The contents of a file that may be in conflict. A link is not followed: settling it would
/// write to where it leads.
pub(crate) fn read(repository: &Repository, path: &Path) -> io::Result<Vec<u8>> {
    let file = repository.inside(path);
    let file = file.ok_or_else(|| odd("That path leads out of the work tree"))?;
    let about = fs::symlink_metadata(&file)?;
    if !about.is_file() {
        return Err(odd("It is no plain file"));
    }
    if about.len() > LARGEST {
        return Err(odd("It is too large to settle here"));
    }
    read_start(&file, LARGEST).ok_or_else(|| odd("It can't be read"))
}

/// Whether a file still has conflicts in it. Staged like that, they would be committed.
pub(super) fn has_markers(repository: &Repository, path: &Path) -> bool {
    read(repository, path).is_ok_and(|text| !places(&text).is_empty())
}

/// Settles one conflict of a file. With none left, the file is staged, which marks it resolved.
pub(super) fn settle(
    git: &Git,
    change: &Change<'_>,
    path: &Path,
    at: usize,
    seen: &Conflict,
    side: Side,
) -> Result<String, Refused> {
    let repository = &git.repository;
    let listed = git.read()?.args(["ls-files", "-u", "-z", "--"]).arg(path);
    if settled(listed.run()?)?.is_empty() {
        return Err(Refused::because("That file isn't in conflict any more"));
    }
    let text = read(repository, path)?;
    if conflicts(&text).get(at) != Some(seen) {
        return Err(Refused::because(
            "That conflict has changed in the file. Look again.",
        ));
    }
    let settled = resolve(&text, at, side).ok_or_else(|| odd("That conflict is gone"))?;
    write_whole(&git.file(path)?, &settled)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let left = places(&settled).len();
    if left > 0 {
        return Ok(format!("{left} left in {name}"));
    }
    said(
        &change
            .tool(Hooks::Off)?
            .args(["add", "--"])
            .arg(path)
            .run()?,
    )?;
    Ok(format!("Resolved {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "start\n<<<<<<< HEAD\nours 1\nours 2\n||||||| 1234567\nbase\n=======\n\
                        theirs\n>>>>>>> topic branch\nbetween\n<<<<<<< HEAD\r\n=======\r\n\
                        caf\u{e9}\r\n>>>>>>> topic\r\nend";

    #[test]
    fn conflicts_are_read_with_their_names() {
        let found = conflicts(TEXT.as_bytes());
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0],
            Conflict {
                ours: "HEAD".into(),
                theirs: "topic branch".into(),
                our_lines: vec!["ours 1".into(), "ours 2".into()],
                their_lines: vec!["theirs".into()],
                line: 2,
            }
        );
        assert_eq!(found[1].their_lines, ["caf\u{e9}"]);
        assert_eq!(found[1].our_lines, [""; 0]);
        assert_eq!(found[1].line, 11);
    }

    #[test]
    fn sides_have_short_names() {
        let mut conflict = conflicts(TEXT.as_bytes()).remove(0);
        assert_eq!(conflict.label(Side::Ours), "HEAD");
        assert_eq!(conflict.label(Side::Theirs), "topic");
        conflict.theirs = format!("{} (Fix the lamp)", "1a2b3c4d".repeat(5));
        assert_eq!(conflict.label(Side::Theirs), "1a2b3c4");
        conflict.theirs = "feature/a-long-name".into();
        assert_eq!(conflict.label(Side::Theirs), "feature/a-long-\u{2026}");
        conflict.theirs = String::new();
        assert_eq!(conflict.label(Side::Theirs), "Theirs");
    }

    #[test]
    fn settling_one_leaves_everything_else_alone() {
        let settle = |at, side| {
            resolve(TEXT.as_bytes(), at, side).map(|text| String::from_utf8(text).unwrap())
        };
        let (first, rest) = TEXT.split_once("between").unwrap();
        assert!(first.contains("||||||| 1234567"));
        for (side, kept) in [
            (Side::Ours, "ours 1\nours 2\n"),
            (Side::Theirs, "theirs\n"),
            (Side::Both, "ours 1\nours 2\ntheirs\n"),
        ] {
            let expected = format!("start\n{kept}between{rest}");
            assert_eq!(settle(0, side), Some(expected));
        }
        let second = settle(1, Side::Theirs).unwrap();
        assert!(second.starts_with(first) && second.ends_with("between\ncaf\u{e9}\r\nend"));
        assert_eq!(settle(2, Side::Ours), None);
    }

    #[test]
    fn what_only_looks_like_a_conflict_is_none() {
        for text in [
            "<<<<<<< HEAD\nnever closed\n=======\n",
            "<<<<<<<<<< ten signs\n=======\n>>>>>>> x\n",
            "=======\n>>>>>>> x\n",
            "<<<<<<< HEAD\n>>>>>>> no middle\n",
            "",
        ] {
            assert!(conflicts(text.as_bytes()).is_empty(), "{text}");
        }
        // Any bytes are kept as they are.
        let bytes = b"\xff\n<<<<<<< a\n\xfe\n=======\n>>>>>>> b\n\xfd";
        assert_eq!(resolve(bytes, 0, Side::Ours).unwrap(), b"\xff\n\xfe\n\xfd");
    }
}
