//! How an archive is locked, as what is added to it must be locked the same way.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::Path;

use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::edit::Shape;
use super::listing::locked_in;
use super::{LONGEST_LISTING, Lock, Secret, run, seven};

/// The largest table of contents of a zip that is read; it has some hundred bytes for a file.
const LARGEST_CONTENTS: u64 = 256 << 20;

/// How what is in an archive is encrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Locked {
    No,
    ZipCrypto,
    ZipAes,
    /// A 7z, its names too when `names`.
    Seven {
        names: bool,
    },
}

/// How `archive` is locked, and a locked file in it to try the password on. A 7z that hides its
/// names is listed only with the right password, so that is tried here.
pub(super) fn of(
    archive: &Path,
    shape: Shape,
    tools: &Tools,
    password: Option<&Secret>,
    cancel: &Cancel,
) -> io::Result<(Locked, Option<OsString>)> {
    match shape {
        Shape::Tar => Ok((Locked::No, None)),
        Shape::Zip => {
            let contents = contents(archive)?;
            Ok(contents.as_deref().map_or((Locked::No, None), zip))
        }
        Shape::Seven => {
            // Without 7z nothing locked can be read either, and reading it says so.
            let Ok(tool) = seven(tools) else {
                return Ok((Locked::No, None));
            };
            let list = |tool: maia_base::tool::Tool, password| {
                let tool = tool.args(["l", "-slt", "-ba", "-t7z", "--"]).arg(archive);
                run(tool, password, LONGEST_LISTING, cancel)
            };
            let answer = list(tool, None)?;
            if answer.ok() {
                let probe = locked_in(&answer.out);
                let how = match probe {
                    Some(_) => Locked::Seven { names: false },
                    None => Locked::No,
                };
                return Ok((how, probe));
            }
            if password.is_none() || !list(seven(tools)?, password)?.ok() {
                return Err(Lock::error(password));
            }
            Ok((Locked::Seven { names: true }, None))
        }
    }
}

/// A number of a zip, whose first byte is its lowest.
fn number(bytes: &[u8], at: usize, length: usize) -> Option<u64> {
    let bytes = bytes.get(at..at.checked_add(length)?)?;
    let add = |all: u64, &byte: &u8| all << 8 | u64::from(byte);
    Some(bytes.iter().rev().fold(0, add))
}

/// The table of contents of a zip, which is at its end. `None` when it is not where it should
/// be.
fn contents(archive: &Path) -> io::Result<Option<Vec<u8>>> {
    /// The last record, with the longest comment there can be, and the pointer before it.
    const END: u64 = 22 + 65_535 + 20;
    let file = File::open(archive)?;
    let length = file.metadata()?.len();
    let mut tail = vec![0; length.min(END) as usize];
    let start = length - tail.len() as u64;
    file.read_exact_at(&mut tail, start)?;
    let Some(at) = memchr::memmem::rfind(&tail, b"PK\x05\x06") else {
        return Ok(None);
    };
    let small = (number(&tail, at + 12, 4), number(&tail, at + 16, 4));
    let (Some(mut size), Some(mut start)) = small else {
        return Ok(None);
    };
    if size == 0xffff_ffff || start == 0xffff_ffff {
        // Too large for those fields: the real ones are in another record.
        let pointer = at.checked_sub(20).and_then(|at| tail.get(at..));
        let pointer = pointer.filter(|pointer| pointer.starts_with(b"PK\x06\x07"));
        let Some(at) = pointer.and_then(|pointer| number(pointer, 8, 8)) else {
            return Ok(None);
        };
        let mut record = [0; 56];
        if at.checked_add(56).is_none_or(|end| end > length) {
            return Ok(None);
        }
        file.read_exact_at(&mut record, at)?;
        let large = (number(&record, 40, 8), number(&record, 48, 8));
        let (Some(large_size), Some(large_start)) = large else {
            return Ok(None);
        };
        (size, start) = (large_size, large_start);
    }
    let fits = start.checked_add(size).is_some_and(|end| end <= length);
    if size > LARGEST_CONTENTS || !fits {
        return Ok(None);
    }
    let mut contents = vec![0; size as usize];
    file.read_exact_at(&mut contents, start)?;
    Ok(Some(contents))
}

/// How the files in a zip with these `contents` are locked, and the smallest of those that are.
fn zip(contents: &[u8]) -> (Locked, Option<OsString>) {
    const RECORD: usize = 46;
    /// The method an entry with AES has in the place of its own.
    const AES: u64 = 99;
    let mut how = Locked::No;
    let mut smallest: Option<(u64, &[u8])> = None;
    let mut rest = contents;
    while rest.starts_with(b"PK\x01\x02") {
        let short = |at| number(rest, at, 2).unwrap_or(0) as usize;
        let name = rest.get(RECORD..RECORD + short(28)).unwrap_or_default();
        if short(8) & 1 == 1 && !name.ends_with(b"/") {
            if number(rest, 10, 2) == Some(AES) {
                how = Locked::ZipAes;
            } else if how == Locked::No {
                how = Locked::ZipCrypto;
            }
            let size = number(rest, 24, 4).unwrap_or(0);
            if smallest.is_none_or(|(known, _)| size < known) {
                smallest = Some((size, name));
            }
        }
        let length = RECORD + short(28) + short(30) + short(32);
        rest = rest.get(length..).unwrap_or_default();
    }
    let name = |(_, name)| OsStr::from_bytes(name).to_owned();
    (how, smallest.map(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    /// An entry of a table of contents.
    fn entry(name: &str, flags: u8, method: u8, size: u8) -> Vec<u8> {
        let mut entry = b"PK\x01\x02".to_vec();
        entry.resize(46, 0);
        entry[8] = flags;
        entry[10] = method;
        entry[24] = size;
        entry[28] = name.len() as u8;
        entry[30] = 3;
        entry.extend_from_slice(name.as_bytes());
        entry.extend_from_slice(&[9; 3]);
        entry
    }

    #[test]
    fn the_smallest_locked_file_is_found() {
        let open = entry("open", 0, 8, 1);
        let folder = entry("d/", 1, 0, 0);
        let (big, small) = (entry("big", 1, 8, 9), entry("small", 1, 99, 2));
        assert_eq!(
            zip(&[open.clone(), folder.clone()].concat()),
            (Locked::No, None)
        );
        let crypto = zip(&[open.clone(), big.clone()].concat());
        assert_eq!(crypto, (Locked::ZipCrypto, Some("big".into())));
        for all in [
            [&open, &folder, &small, &big],
            [&big, &small, &open, &folder],
        ] {
            let all: Vec<u8> = all.into_iter().flatten().copied().collect();
            assert_eq!(zip(&all), (Locked::ZipAes, Some("small".into())));
            for length in 0..all.len() {
                zip(&all[..length]);
            }
        }
    }

    #[test]
    fn a_zip_that_lies_about_itself_is_only_not_understood() {
        let f = Fixture::new("contents");
        let path = f.path("x.zip");
        let entry = entry("a", 1, 8, 1);
        let whole = |size: u32, start: u32| {
            let mut bytes = b"before".to_vec();
            bytes.extend_from_slice(&entry);
            bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0\0\0\0\0");
            bytes.extend_from_slice(&size.to_le_bytes());
            bytes.extend_from_slice(&start.to_le_bytes());
            bytes.extend_from_slice(b"\x07\0comment");
            std::fs::write(&path, bytes).unwrap();
            contents(&path).unwrap()
        };
        assert_eq!(whole(entry.len() as u32, 6), Some(entry.clone()));
        for (size, start) in [(entry.len() as u32, 600), (u32::MAX - 1, 1), (u32::MAX, 0)] {
            assert_eq!(whole(size, start), None);
        }
        std::fs::write(&path, "PK").unwrap();
        assert_eq!(contents(&path).unwrap(), None);
    }
}
