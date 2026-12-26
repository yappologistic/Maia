//! The table of contents of a zip, which is at its end.

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use maia_base::files::read_exact_at;
use maia_base::time;

/// The largest that is read; it has some hundred bytes for a file.
const LARGEST: u64 = 256 << 20;
/// What each file in it begins with.
const ENTRY: &[u8] = b"PK\x01\x02";
/// What a number is that does not fit; the real one is elsewhere.
const ELSEWHERE: u64 = 0xffff_ffff;

/// A number of a zip, whose first byte is its lowest.
fn number(bytes: &[u8], at: usize, length: usize) -> Option<u64> {
    let bytes = bytes.get(at..at.checked_add(length)?)?;
    let add = |all: u64, &byte: &u8| all << 8 | u64::from(byte);
    Some(bytes.iter().rev().fold(0, add))
}

/// The table of `archive`. `None` when it is not where it should be.
pub(super) fn of(archive: &Path) -> io::Result<Option<Vec<u8>>> {
    /// The last record, with the longest comment there can be, and the pointer before it.
    const END: u64 = 22 + 65_535 + 20;
    let file = File::open(archive)?;
    let length = file.metadata()?.len();
    let mut tail = vec![0; length.min(END) as usize];
    let start = length - tail.len() as u64;
    read_exact_at(&file, &mut tail, start)?;
    let Some(at) = memchr::memmem::rfind(&tail, b"PK\x05\x06") else {
        return Ok(None);
    };
    let small = (number(&tail, at + 12, 4), number(&tail, at + 16, 4));
    let (Some(mut size), Some(mut start)) = small else {
        return Ok(None);
    };
    if size == ELSEWHERE || start == ELSEWHERE {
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
        read_exact_at(&file, &mut record, at)?;
        let large = (number(&record, 40, 8), number(&record, 48, 8));
        let (Some(large_size), Some(large_start)) = large else {
            return Ok(None);
        };
        (size, start) = (large_size, large_start);
    }
    let fits = start.checked_add(size).is_some_and(|end| end <= length);
    if size > LARGEST || !fits {
        return Ok(None);
    }
    let mut contents = vec![0; size as usize];
    read_exact_at(&file, &mut contents, start)?;
    // Another archive may have a zip at its end, which counts from its own start.
    let is_one = contents.is_empty() || contents.starts_with(ENTRY);
    Ok(is_one.then_some(contents))
}

/// Whether every name in a table is in the letters that are the same everywhere, as most programs
/// write them by now, some without saying so. Others have those of the computer it was made on.
pub(super) fn is_text(contents: &[u8]) -> bool {
    entries(contents).all(|entry| std::str::from_utf8(entry.name()).is_ok())
}

/// One file in a zip.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry<'a>(&'a [u8]);

/// Those in a table. One that makes no sense ends it.
pub(super) fn entries(contents: &[u8]) -> impl Iterator<Item = Entry<'_>> {
    let mut rest = contents;
    std::iter::from_fn(move || {
        let entry = Entry(rest).filter()?;
        rest = rest.get(entry.length()..).unwrap_or_default();
        Some(entry)
    })
}

impl<'a> Entry<'a> {
    /// What comes before its name.
    const HEAD: usize = 46;

    fn filter(self) -> Option<Self> {
        self.0.starts_with(ENTRY).then_some(self)
    }

    fn short(self, at: usize) -> usize {
        number(self.0, at, 2).unwrap_or(0) as usize
    }

    fn length(self) -> usize {
        Self::HEAD + self.short(28) + self.short(30) + self.short(32)
    }

    pub(super) fn name(self) -> &'a [u8] {
        let name = self.0.get(Self::HEAD..Self::HEAD + self.short(28));
        name.unwrap_or_default()
    }

    pub(super) fn is_locked(self) -> bool {
        self.short(8) & 1 == 1
    }

    /// The number of how it is packed.
    pub(super) fn method(self) -> usize {
        self.short(10)
    }

    pub(super) fn is_folder(self) -> bool {
        const FOLDER: u64 = 0x10;
        let marks = number(self.0, 38, 4).unwrap_or(0);
        self.name().ends_with(b"/") || (!self.is_from_unix() && marks & FOLDER != 0)
    }

    pub(super) fn is_link(self) -> bool {
        let mode = number(self.0, 40, 2).unwrap_or(0);
        self.is_from_unix() && mode & 0o170_000 == 0o120_000
    }

    /// Linux and the like, or macOS.
    fn is_from_unix(self) -> bool {
        matches!(self.0.get(5), Some(3 | 19))
    }

    pub(super) fn size(self) -> Option<u64> {
        let size = number(self.0, 24, 4)?;
        if size == ELSEWHERE {
            // The first of those that did not fit.
            self.more(0x0001).and_then(|more| number(more, 0, 8))
        } else {
            Some(size)
        }
    }

    pub(super) fn modified(self) -> Option<SystemTime> {
        // To the second, where whoever made it wrote that down.
        let exact = self
            .more(0x5455)
            .filter(|more| more.first().is_some_and(|has| has & 1 == 1));
        if let Some(seconds) = exact.and_then(|more| number(more, 1, 4)) {
            return Some(time::from_seconds(i64::from(seconds as u32 as i32)));
        }
        let (at, day) = (self.short(12) as i32, self.short(14) as i32);
        let (year, month, day) = (1980 + (day >> 9), day >> 5 & 15, day & 31);
        if month == 0 || day == 0 {
            return None;
        }
        time::from_local(year, month, day, at >> 11, at >> 5 & 63, (at & 31) * 2)
            .map(time::from_seconds)
    }

    /// What else is said of it under this number.
    fn more(self, wanted: u64) -> Option<&'a [u8]> {
        let start = Self::HEAD + self.short(28);
        let mut rest = self.0.get(start..start + self.short(30))?;
        loop {
            let length = 4 + number(rest, 2, 2)? as usize;
            if number(rest, 0, 2)? == wanted {
                return rest.get(4..length);
            }
            rest = rest.get(length..)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    #[test]
    fn a_zip_that_lies_about_itself_is_only_not_understood() {
        let f = Fixture::new("contents");
        let path = f.path("x.zip");
        let entry = b"PK\x01\x02 and more".to_vec();
        let whole = |size: u32, start: u32| {
            let mut bytes = b"before".to_vec();
            bytes.extend_from_slice(&entry);
            bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0\0\0\0\0");
            bytes.extend_from_slice(&size.to_le_bytes());
            bytes.extend_from_slice(&start.to_le_bytes());
            bytes.extend_from_slice(b"\x07\0comment");
            std::fs::write(&path, bytes).unwrap();
            of(&path).unwrap()
        };
        assert_eq!(whole(entry.len() as u32, 6), Some(entry.clone()));
        for (size, start) in [(entry.len() as u32, 600), (u32::MAX - 1, 1), (u32::MAX, 0)] {
            assert_eq!(whole(size, start), None);
        }
        std::fs::write(&path, "PK").unwrap();
        assert_eq!(of(&path).unwrap(), None);
        let within = b"others PK\x05\x06\0\0\0\0\0\0\0\0\x03\0\0\0\0\0\0\0\0\0";
        std::fs::write(&path, within).unwrap();
        assert_eq!(of(&path).unwrap(), None, "a zip in something else");
    }
}
