//! The files of a zip: read one by one, written, and carried from one zip into another as they are.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::time::SystemTime;

use maia_base::files::{read_at, read_exact_at};
use maia_base::time;
use rune_deflate::{Crc32, Decoder, Format};

use super::contents::{self, ENTRY};
use super::pour::{Press, count, damaged, pour};
use super::tar::{Entry, Kind};
use crate::job::state::State;

/// What comes before the bytes of each.
const LOCAL: &[u8] = b"PK\x03\x04";
/// How they are packed: not at all, or pressed.
const PLAIN: u16 = 0;
const PRESSED: u16 = 8;
/// A name is UTF-8; and the sizes come after the bytes.
const IS_TEXT: u16 = 1 << 11;
const SIZES_AFTER: u16 = 1 << 3;
/// What has no room for a larger number says this, and the number is elsewhere.
const ELSEWHERE: u64 = 0xffff_ffff;
/// Files from this size on get room for larger numbers, as pressing can make one a little longer.
const LARGE: u64 = ELSEWHERE - (ELSEWHERE >> 6);

/// All that the table of a zip says of one file.
#[derive(Clone, Debug, Default)]
pub(super) struct Record {
    pub(super) made: u16,
    pub(super) flags: u16,
    pub(super) method: u16,
    pub(super) time: u32,
    pub(super) sum: u32,
    pub(super) packed: u64,
    pub(super) size: u64,
    pub(super) name: Vec<u8>,
    /// What else is said of it, but for sizes.
    pub(super) more: Vec<u8>,
    pub(super) note: Vec<u8>,
    pub(super) marks: u32,
    pub(super) start: u64,
}

/// `number`, or where there is no room for it that it is elsewhere.
fn short(number: u64) -> [u8; 4] {
    u32::try_from(number).unwrap_or(u32::MAX).to_le_bytes()
}

/// The numbers that did not fit.
fn large(numbers: &[u64]) -> Vec<u8> {
    let mut large = Vec::new();
    if !numbers.is_empty() {
        large.extend(1_u16.to_le_bytes());
        large.extend((numbers.len() as u16 * 8).to_le_bytes());
        large.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    }
    large
}

impl Record {
    /// What both headers of a file say of it.
    fn both(&self, is_large: bool) -> Vec<u8> {
        let needs: u16 = if is_large { 45 } else { 20 };
        let mut both = needs.to_le_bytes().to_vec();
        for one in [self.flags, self.method] {
            both.extend(one.to_le_bytes());
        }
        both.extend(self.time.to_le_bytes());
        both.extend(self.sum.to_le_bytes());
        both
    }

    /// What comes before its bytes.
    fn local(&self) -> Vec<u8> {
        let is_large = self.size.max(self.packed) >= LARGE;
        let sizes = [self.size, self.packed];
        let more = large(if is_large { &sizes } else { &[] });
        let mut local = [LOCAL, &self.both(is_large)].concat();
        for size in [self.packed, self.size] {
            local.extend(short(if is_large { ELSEWHERE } else { size }));
        }
        local.extend((self.name.len() as u16).to_le_bytes());
        local.extend((more.len() as u16).to_le_bytes());
        [local, self.name.clone(), more].concat()
    }

    /// Its place in the table.
    fn listed(&self) -> Vec<u8> {
        let numbers = [self.size, self.packed, self.start];
        let too_large: Vec<u64> = numbers.into_iter().filter(|it| *it >= ELSEWHERE).collect();
        let more = [large(&too_large), self.more.clone()].concat();
        let mut listed = [ENTRY, &self.made.to_le_bytes()].concat();
        listed.extend(self.both(!too_large.is_empty()));
        listed.extend(short(self.packed));
        listed.extend(short(self.size));
        for length in [self.name.len(), more.len(), self.note.len()] {
            listed.extend((length as u16).to_le_bytes());
        }
        // It starts in this very file, and nothing is said about whether it is text.
        listed.extend([0; 4]);
        listed.extend(self.marks.to_le_bytes());
        listed.extend(short(self.start));
        [listed, self.name.clone(), more, self.note.clone()].concat()
    }
}

/// A moment as the headers have it, in the person's own time and to two seconds.
fn clock(at: SystemTime) -> u32 {
    let at = time::local(time::seconds(at));
    let Ok(year) = u32::try_from(at.year - 1980) else {
        return 1 << 21 | 1 << 16;
    };
    let day = year.min(127) << 9 | at.month << 5 | at.day;
    day << 16 | at.hour << 11 | at.minute << 5 | (at.second.min(59) / 2)
}

/// The same to the second and in no time zone, as far as four bytes go.
fn exact(at: SystemTime) -> Vec<u8> {
    let seconds = i32::try_from(time::seconds(at));
    let said = |seconds: i32| [&b"UT\x05\0\x01"[..], &seconds.to_le_bytes()].concat();
    seconds.map_or(Vec::new(), said)
}

/// Part of a file. What is read of it counts as done.
struct Part<'a> {
    file: &'a File,
    at: u64,
    left: u64,
    state: &'a State,
}

impl Read for Part<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let most = self.left.min(into.len() as u64) as usize;
        let read = read_at(self.file, into.get_mut(..most).unwrap_or_default(), self.at)?;
        self.at += read as u64;
        self.left -= read as u64;
        count(self.state, read as u64);
        Ok(read)
    }
}

/// The bytes of a file in a zip as they were before they were packed. Whether they are right is
/// known at their end.
pub(super) struct Body<'a> {
    from: From<'a>,
    left: u64,
    sum: Crc32,
    right: u32,
}

enum From<'a> {
    Plain(Part<'a>),
    Pressed(Box<Decoder<Part<'a>>>),
}

/// Where the bytes of a file are whose own header is at `start`.
fn bytes_at(file: &File, start: u64) -> io::Result<u64> {
    let mut head = [0; 30];
    read_exact_at(file, &mut head, start)?;
    if !head.starts_with(LOCAL) {
        return Err(damaged());
    }
    let [.., a, b, c, d] = head;
    let length = |bytes| u64::from(u16::from_le_bytes(bytes));
    Ok(start + 30 + length([a, b]) + length([c, d]))
}

/// Whether one that is packed so can be read here.
pub(super) fn is_known(entry: contents::Entry<'_>) -> bool {
    [PLAIN, PRESSED].map(usize::from).contains(&entry.method())
}

impl<'a> Body<'a> {
    pub(super) fn of(
        file: &'a File,
        entry: contents::Entry<'_>,
        state: &'a State,
    ) -> io::Result<Self> {
        let (packed, start) = entry.packed().ok_or_else(damaged)?;
        let part = Part {
            file,
            at: bytes_at(file, start)?,
            left: packed,
            state,
        };
        Ok(Self {
            from: if entry.method() == usize::from(PLAIN) {
                From::Plain(part)
            } else {
                From::Pressed(Box::new(Decoder::new(part, Format::Raw)))
            },
            left: entry.size().ok_or_else(damaged)?,
            sum: Crc32::new(),
            right: entry.sum().ok_or_else(damaged)?,
        })
    }
}

impl Read for Body<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if into.is_empty() {
            return Ok(0);
        }
        let read = match &mut self.from {
            From::Plain(part) => part.read(into),
            From::Pressed(part) => part.read(into),
        }?;
        self.sum.update(into.get(..read).unwrap_or_default());
        self.left = self.left.checked_sub(read as u64).ok_or_else(damaged)?;
        if read == 0 && (self.left != 0 || self.sum.checksum() != self.right) {
            return Err(damaged());
        }
        Ok(read)
    }
}

/// Bytes on their way through, summed up.
struct Summed<R> {
    from: R,
    sum: Crc32,
}

impl<R: Read> Read for Summed<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(into)?;
        self.sum.update(into.get(..read).unwrap_or_default());
        Ok(read)
    }
}

/// Writes a zip.
pub(super) struct Writer {
    to: BufWriter<File>,
    table: Vec<u8>,
    files: u64,
    level: u8,
}

impl Writer {
    pub(super) fn new(to: File, level: u8) -> Self {
        Self {
            to: BufWriter::with_capacity(256 << 10, to),
            table: Vec::new(),
            files: 0,
            level,
        }
    }

    fn note(&mut self, record: &Record) {
        self.table.extend(record.listed());
        self.files += 1;
    }

    /// Adds `entry` with its bytes. Says how many there were.
    pub(super) fn add(
        &mut self,
        state: &State,
        entry: &Entry,
        from: &mut dyn Read,
    ) -> io::Result<u64> {
        // Marks of Linux, which say of a link that it is one, and those of Windows.
        let (mode, marks) = match (&entry.kind, entry.is_fixed) {
            (Kind::Folder, _) => (0o040_755, 0x10),
            (Kind::Link(_), _) => (0o120_777, 0),
            (_, false) => (0o100_644, 0),
            (_, true) => (0o100_444, 1),
        };
        let mut name = entry.path.clone();
        if entry.kind == Kind::Folder {
            name.push(b'/');
        }
        if name.len() > usize::from(u16::MAX) || std::str::from_utf8(&name).is_err() {
            return Err(io::Error::other("its name is none that a zip can hold"));
        }
        let has_bytes = entry.kind == Kind::File && entry.size > 0;
        let mut record = Record {
            made: 0x031e,
            flags: if name.is_ascii() { 0 } else { IS_TEXT },
            method: if has_bytes { PRESSED } else { PLAIN },
            time: entry.modified.map_or(1 << 21 | 1 << 16, clock),
            size: entry.size,
            name,
            more: entry.modified.map_or(Vec::new(), exact),
            marks: mode << 16 | marks,
            start: self.to.stream_position()?,
            ..Record::default()
        };
        // Kept as long as it is now, so that it can be written once more in the same place.
        let is_large = entry.size >= LARGE;
        self.to.write_all(&record.local())?;
        let begun = self.to.stream_position()?;
        let mut from = Summed {
            from,
            sum: Crc32::new(),
        };
        if let Kind::Link(target) = &entry.kind {
            from.sum.update(target);
            self.to.write_all(target)?;
            record.size = target.len() as u64;
        } else if has_bytes {
            let each = |bytes| {
                count(state, bytes);
                Ok(())
            };
            let mut press = Press::new(&mut self.to, Format::Raw, self.level);
            record.size = pour(state, &mut from, &mut press, each)?;
            press.finish()?;
        }
        let end = self.to.stream_position()?;
        record.packed = end - begun;
        record.sum = from.sum.finalize();
        if is_large != (record.size.max(record.packed) >= LARGE) {
            return Err(io::Error::other("it changed while it was read"));
        }
        self.to.seek(SeekFrom::Start(record.start))?;
        self.to.write_all(&record.local())?;
        self.to.seek(SeekFrom::Start(end))?;
        self.note(&record);
        Ok(record.size)
    }

    /// Adds what is `entry` in the zip `file`, packed as it is there, by another name if one is
    /// given.
    pub(super) fn carry(
        &mut self,
        state: &State,
        file: &File,
        entry: contents::Entry<'_>,
        name: Option<Vec<u8>>,
    ) -> io::Result<()> {
        /// What says the name once more, for those that do not take it from its place.
        const NAMED: [u8; 2] = [0x75, 0x70];
        let mut record = entry.record(NAMED).ok_or_else(damaged)?;
        if let Some(name) = name {
            record.flags |= if name.is_ascii() { 0 } else { IS_TEXT };
            record.name = name;
        }
        let mut part = Part {
            file,
            at: bytes_at(file, record.start)?,
            left: record.packed,
            state,
        };
        record.flags &= !SIZES_AFTER;
        record.start = self.to.stream_position()?;
        self.to.write_all(&record.local())?;
        let carried = pour(state, &mut part, &mut self.to, |_| Ok(()))?;
        if carried != record.packed {
            return Err(damaged());
        }
        self.note(&record);
        Ok(())
    }

    /// Writes the table.
    pub(super) fn finish(mut self) -> io::Result<()> {
        let start = self.to.stream_position()?;
        let size = self.table.len() as u64;
        self.to.write_all(&self.table)?;
        let is_large = start.max(size) >= ELSEWHERE || self.files >= u64::from(u16::MAX);
        if is_large {
            let mut end = b"PK\x06\x06".to_vec();
            end.extend(44_u64.to_le_bytes());
            end.extend([45, 3, 45, 0]);
            end.extend([0; 8]);
            for number in [self.files, self.files, size, start] {
                end.extend(number.to_le_bytes());
            }
            // Where that is, for who reads from the end.
            end.extend(b"PK\x06\x07\0\0\0\0");
            end.extend((start + size).to_le_bytes());
            end.extend(1_u32.to_le_bytes());
            self.to.write_all(&end)?;
        }
        let files = u16::try_from(self.files).unwrap_or(u16::MAX).to_le_bytes();
        let mut end = b"PK\x05\x06\0\0\0\0".to_vec();
        end.extend([files, files].concat());
        end.extend(short(size));
        end.extend(short(start));
        end.extend([0; 2]);
        self.to.write_all(&end)?;
        self.to.flush()
    }
}
