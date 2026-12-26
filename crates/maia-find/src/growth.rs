//! What grew: the sizes counted in a folder, kept so that the next count, on a later day, can
//! say what changed since.
//!
//! The file has a block for each reading: `@day`, `seconds` and the folder, with tabs between,
//! then a line of size, tab and name for each thing in it. Names are written as they are, so one
//! with a tab or a line break is left out. These functions read and write the disk.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use maia_base::work::lock;
use maia_base::{files, say, time};
use memchr::memchr2;

/// Readings kept of each folder: the newest few days.
const DAYS: usize = 4;
/// Folders kept: the ones counted last.
const FOLDERS: usize = 400;
/// A folder that holds more is not kept: its reading would outweigh all the rest.
pub const MOST_ITEMS: usize = 5000;
/// Names kept in all. The file is written anew each time, so it stays at a few megabytes.
const MOST_NAMES: usize = 100_000;
/// The longest file read back: [`MOST_NAMES`] of the longest names there can be.
const LONGEST: u64 = 32 << 20;
/// Smaller changes are none: caches and logs are never still.
const SAME: u64 = 64 << 10;

/// Two counts that end together must not write over each other's.
static WRITING: Mutex<()> = Mutex::new(());

/// The sizes of what a folder held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The day, as [`time::local_day`] counts them.
    pub day: i64,
    /// When, in seconds since 1970.
    pub at: i64,
    /// The folder.
    pub folder: PathBuf,
    /// Bytes by name.
    pub sizes: HashMap<OsString, u64>,
}

impl Reading {
    /// All of it together.
    pub fn total(&self) -> u64 {
        self.sizes
            .values()
            .fold(0, |sum, &size| sum.saturating_add(size))
    }

    /// The day in few letters: "Oct 18".
    pub fn label(&self) -> String {
        time::format(self.at, "%b %-d")
    }
}

/// A reading as it lies in the file.
#[derive(Clone, Copy)]
struct Entry<'a> {
    day: i64,
    at: i64,
    folder: &'a [u8],
    /// Its lines, each with its end.
    lines: &'a [u8],
}

impl<'a> Entry<'a> {
    fn names(&self) -> usize {
        memchr::memchr_iter(b'\n', self.lines).count()
    }

    fn sizes(&self) -> impl Iterator<Item = (&'a [u8], u64)> {
        self.lines.split(|&byte| byte == b'\n').filter_map(|line| {
            let tab = memchr::memchr(b'\t', line)?;
            let (size, name) = line.split_at_checked(tab)?;
            let size = std::str::from_utf8(size).ok()?.parse().ok()?;
            Some((name.get(1..)?, size))
        })
    }
}

/// What the file holds. A block whose first line makes no sense is passed over.
fn entries(text: &[u8]) -> Vec<Entry<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = memchr::memmem::find(rest, b"\n@").map_or(rest.len(), |at| at + 1);
        let (block, after) = rest.split_at(end);
        rest = after;
        let entry = || {
            let end = memchr::memchr(b'\n', block)?;
            let (head, lines) = block.split_at_checked(end)?;
            let mut parts = head.strip_prefix(b"@")?.splitn(3, |&byte| byte == b'\t');
            let mut number = || std::str::from_utf8(parts.next()?).ok()?.parse().ok();
            let (day, at) = (number()?, number()?);
            Some(Entry {
                day,
                at,
                folder: parts.next()?,
                lines: lines.get(1..)?,
            })
        };
        out.extend(entry());
    }
    out
}

/// The newest reading of `folder` from before `today`, out of the file at `book`.
pub fn earlier(book: &Path, folder: &Path, today: i64) -> Option<Reading> {
    let text = files::read_start(book, LONGEST)?;
    let entry = entries(&text)
        .into_iter()
        .filter(|entry| entry.folder == folder.as_os_str().as_bytes() && entry.day < today)
        .max_by_key(|entry| entry.at)?;
    Some(Reading {
        day: entry.day,
        at: entry.at,
        folder: folder.to_path_buf(),
        sizes: entry
            .sizes()
            .map(|(name, size)| (OsStr::from_bytes(name).to_owned(), size))
            .collect(),
    })
}

/// Keeps a reading in the file at `book`, in place of one of the same day.
pub fn note(book: &Path, reading: &Reading) -> io::Result<()> {
    let breaks = |name: &[u8]| memchr2(b'\n', b'\t', name).is_some();
    let folder = reading.folder.as_os_str().as_bytes();
    if breaks(folder) || reading.sizes.len() > MOST_ITEMS {
        return Ok(());
    }
    let mut lines = Vec::new();
    for (name, size) in &reading.sizes {
        if !breaks(name.as_bytes()) {
            write!(lines, "{size}\t")?;
            lines.extend_from_slice(name.as_bytes());
            lines.push(b'\n');
        }
    }
    let _writing = lock(&WRITING);
    let text = files::read_start(book, LONGEST).unwrap_or_default();
    let mut all = entries(&text);
    all.retain(|other| other.folder != folder || other.day != reading.day);
    all.push(Entry {
        day: reading.day,
        at: reading.at,
        folder,
        lines: &lines,
    });
    let mut out = Vec::with_capacity(text.len() + lines.len() + 64);
    for entry in kept(all) {
        write!(out, "@{}\t{}\t", entry.day, entry.at)?;
        out.extend_from_slice(entry.folder);
        out.push(b'\n');
        out.extend_from_slice(entry.lines);
    }
    files::write_whole(book, &out)
}

/// The newest days of each folder, of as many folders as there is room for, the ones counted
/// last first.
fn kept(mut all: Vec<Entry<'_>>) -> Vec<Entry<'_>> {
    all.sort_by_key(|entry| Reverse(entry.at));
    let mut days: HashMap<&[u8], usize> = HashMap::new();
    all.retain(|entry| {
        let days = days.entry(entry.folder).or_default();
        *days += 1;
        *days <= DAYS
    });
    let mut names: HashMap<&[u8], usize> = HashMap::new();
    for entry in &all {
        *names.entry(entry.folder).or_default() += entry.names();
    }
    let (mut folders, mut used) = (HashSet::new(), 0);
    for entry in &all {
        if folders.contains(entry.folder) {
            continue;
        }
        used += names.get(entry.folder).copied().unwrap_or_default();
        if folders.len() == FOLDERS || (used > MOST_NAMES && !folders.is_empty()) {
            break;
        }
        folders.insert(entry.folder);
    }
    all.retain(|entry| folders.contains(entry.folder));
    all
}

/// A change in size as it is written beside a row: "+9.1 GB", "−3.2 GB", "same".
pub fn change(bytes: i64) -> String {
    let size = bytes.unsigned_abs();
    if size < SAME {
        return "same".into();
    }
    let sign = if bytes > 0 { '+' } else { '−' };
    format!("{sign}{}", say::size(size))
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use super::*;
    use crate::testing::Tree;

    const DAY: i64 = 86_400;

    fn reading(folder: &str, day: i64, sizes: &[(&str, u64)]) -> Reading {
        Reading {
            day,
            at: day * DAY + 3600,
            folder: folder.into(),
            sizes: sizes
                .iter()
                .map(|&(name, size)| (name.into(), size))
                .collect(),
        }
    }

    #[test]
    fn the_reading_of_an_earlier_day_is_found_again() {
        let tree = Tree::new("growth");
        let book = tree.path("maia/space-readings");
        let at = Path::new("/data/Projects");
        let of = |day, sizes: &[(&str, u64)]| reading("/data/Projects", day, sizes);
        assert_eq!(earlier(&book, at, 100), None);
        let first = of(100, &[("maia", 5_000_000), ("site", 2_000)]);
        note(&book, &first).unwrap();
        assert_eq!(earlier(&book, at, 100), None, "today's own is not earlier");
        assert_eq!(earlier(&book, at, 101), Some(first.clone()));
        assert_eq!(first.total(), 5_002_000);
        note(&book, &of(100, &[("maia", 7)])).unwrap();
        assert_eq!(
            earlier(&book, at, 101).unwrap().sizes.len(),
            1,
            "the last of a day stands"
        );
        for day in 101..110 {
            note(&book, &of(day, &[("maia", 1)])).unwrap();
        }
        assert_eq!(earlier(&book, at, 109).unwrap().day, 108);
        assert_eq!(earlier(&book, at, 200).unwrap().day, 109);
        assert_eq!(earlier(&book, at, 107).unwrap().day, 106);
        assert_eq!(earlier(&book, at, 106), None, "four days are kept");
    }

    #[test]
    fn names_that_would_break_the_file_are_left_out() {
        let tree = Tree::new("growth-names");
        let book = tree.path("book");
        let odd = OsString::from_vec(b"\xff\xfe".to_vec());
        let mut of = reading(
            "/a",
            1,
            &[
                ("ok", 1),
                ("bad\tname", 2),
                ("line\nbreak", 3),
                ("@5\t5\t/x", 4),
                ("@x", 6),
            ],
        );
        of.sizes.insert(odd.clone(), 5);
        note(&book, &of).unwrap();
        note(&book, &reading("/we\nird", 1, &[("x", 1)])).unwrap();
        let back = earlier(&book, Path::new("/a"), 2).unwrap();
        assert_eq!(
            back.sizes,
            HashMap::from([("ok".into(), 1), (odd, 5), ("@x".into(), 6)])
        );
        assert!(!std::fs::read_to_string(&book).is_ok_and(|text| text.contains("ird")));
        // What someone else made of the file does no harm.
        tree.file("book", b"5\tx\n@\n@1\t2\n9\ty\n@1\t2\t/b\nz\t1\n7\tw\n@3");
        let back = earlier(&book, Path::new("/b"), 2).unwrap();
        assert_eq!(back.sizes, HashMap::from([("w".into(), 7)]));
    }

    #[test]
    fn the_folders_counted_last_are_kept() {
        let tree = Tree::new("growth-many");
        let book = tree.path("book");
        for n in 0..FOLDERS as i64 + 20 {
            let mut of = reading(&format!("/many/{n}"), 5, &[("x", 1)]);
            of.at += n;
            note(&book, &of).unwrap();
        }
        assert!(earlier(&book, Path::new("/many/419"), 6).is_some());
        assert!(earlier(&book, Path::new("/many/20"), 6).is_some());
        assert_eq!(earlier(&book, Path::new("/many/19"), 6), None);
        // Large ones push the rest out, never themselves.
        let names: Vec<String> = (0..MOST_ITEMS).map(|n| n.to_string()).collect();
        let sizes: Vec<(&str, u64)> = names.iter().map(|name| (&**name, 1)).collect();
        for n in 0..25 {
            let mut of = reading(&format!("/big/{n}"), 6, &sizes);
            of.at += n;
            note(&book, &of).unwrap();
        }
        assert!(earlier(&book, Path::new("/big/24"), 7).is_some());
        assert!(earlier(&book, Path::new("/big/5"), 7).is_some());
        assert_eq!(earlier(&book, Path::new("/many/419"), 7), None);
        let mut more = reading("/more", 7, &sizes);
        more.sizes.insert("one more".into(), 1);
        note(&book, &more).unwrap();
        assert_eq!(earlier(&book, Path::new("/more"), 8), None);
    }

    #[test]
    fn a_change_is_said_with_its_sign() {
        assert_eq!(change(0), "same");
        assert_eq!(change(-60_000), "same");
        assert_eq!(
            change(9_100_000_000),
            format!("+{}", say::size(9_100_000_000))
        );
        assert_eq!(
            change(-3_200_000_000),
            format!("−{}", say::size(3_200_000_000))
        );
        assert_eq!(change(i64::MIN), format!("−{}", say::size(1 << 63)));
    }
}
