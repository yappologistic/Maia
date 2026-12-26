//! A tar, read and written as a stream. It is written in the kind that names of every script fit
//! into (pax), and read as GNU's and older programs write it too.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::ops::Range;
use std::time::{Duration, SystemTime};

use super::pour::{count, damaged, pour};
use crate::job::state::State;

pub(super) const BLOCK: usize = 512;
/// The most that is known of one file: far more than any name.
const MOST_KNOWN: u64 = 16 << 20;
/// Longer than what the first header has room for.
const LARGE: u64 = 1 << 33;

/// What one is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    Folder,
    /// A link that leads there.
    Link(Vec<u8>),
    /// One more name of what is at that path in the archive.
    Same(Vec<u8>),
    /// A pipe or a device.
    Other,
}

/// Something in a tar. Its bytes come after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// Where, with `/` between the names.
    pub(super) path: Vec<u8>,
    pub(super) kind: Kind,
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
    /// Not even its owner may change it.
    pub(super) is_fixed: bool,
}

/// What is said of a file before its own header, as "path" and the like.
#[derive(Debug, Default)]
struct Known {
    path: Option<Vec<u8>>,
    target: Option<Vec<u8>>,
    size: Option<u64>,
    modified: Option<SystemTime>,
    /// Its length, when what is stored are only the parts that are not empty.
    whole: Option<u64>,
    /// Those parts are said in a way of older programs.
    is_odd: bool,
}

/// Reads one, thing by thing. Reading from it gives the bytes of the last.
pub(super) struct Reader<R> {
    from: R,
    /// The headers of the last, as they were.
    raw: Vec<u8>,
    /// Bytes of it that are not read yet, and what fills up its last block.
    left: u64,
    padding: u64,
    /// The parts of it that are not empty, and where in it reading is.
    parts: VecDeque<Range<u64>>,
    at: u64,
    size: u64,
}

/// Whether the sum in a header is that of its bytes. Some old programs added them up as if half of
/// them were below nothing.
pub(super) fn adds_up(block: &[u8; BLOCK]) -> bool {
    let sum = |value: fn(u8) -> i64| -> i64 {
        let bytes = block.iter().enumerate();
        bytes
            .map(|(at, byte)| {
                value(if (148..156).contains(&at) {
                    b' '
                } else {
                    *byte
                })
            })
            .sum()
    };
    let said = number(block, 148..156).and_then(|said| i64::try_from(said).ok());
    said.is_some_and(|said| {
        said == sum(i64::from) || said == sum(|byte| i64::from(byte.cast_signed()))
    })
}

/// What is said of a file with empty parts that are told in an old way.
fn odd() -> io::Error {
    io::Error::other("A file in it has holes in a way that only GNU tar reads")
}

/// What fills up the last block of so many bytes.
fn padding(size: u64) -> u64 {
    size.wrapping_neg() % BLOCK as u64
}

fn field(block: &[u8; BLOCK], at: Range<usize>) -> &[u8] {
    let field = block.get(at).unwrap_or_default();
    let end = memchr::memchr(0, field).unwrap_or(field.len());
    field.get(..end).unwrap_or(field)
}

/// A number of a header: in digits of eight, or one too large for those.
fn number(block: &[u8; BLOCK], at: Range<usize>) -> Option<u64> {
    let bytes = block.get(at.clone())?;
    if let Some((0x80, rest)) = bytes.split_first() {
        let add = |all: u64, &byte: &u8| all.checked_mul(256)?.checked_add(u64::from(byte));
        return rest.iter().try_fold(0, add);
    }
    let text = std::str::from_utf8(field(block, at)).ok()?.trim();
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

/// "1798317643.25", or a day before 1970 with a minus.
fn moment(text: &str) -> Option<SystemTime> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let seconds: i64 = whole.parse().ok()?;
    let digits: String = part.chars().chain("000000000".chars()).take(9).collect();
    let part = Duration::from_nanos(digits.parse().ok()?);
    let from = SystemTime::UNIX_EPOCH;
    let length = Duration::from_secs(seconds.unsigned_abs());
    if text.starts_with('-') {
        from.checked_sub(length)?.checked_sub(part)
    } else {
        from.checked_add(length)?.checked_add(part)
    }
}

/// The first record of "30 mtime=1798317643.149230818\n" and what follows: its key, its value, and
/// the others.
fn first_record(bytes: &[u8]) -> Option<([&[u8]; 2], &[u8])> {
    let space = memchr::memchr(b' ', bytes)?;
    let length = std::str::from_utf8(bytes.get(..space)?).ok()?;
    let length: usize = length.parse().ok()?;
    let record = bytes.get(space + 1..length.checked_sub(1)?)?;
    let equals = memchr::memchr(b'=', record)?;
    let (key, value) = (record.get(..equals)?, record.get(equals + 1..)?);
    Some(([key, value], bytes.get(length..)?))
}

impl Known {
    /// Takes in such records.
    fn read(&mut self, mut bytes: &[u8]) -> Option<()> {
        while !bytes.is_empty() {
            let ([key, value], others) = first_record(bytes)?;
            bytes = others;
            let text = || std::str::from_utf8(value).ok();
            match key {
                b"path" if self.path.is_none() => self.path = Some(value.to_vec()),
                b"GNU.sparse.name" => self.path = Some(value.to_vec()),
                b"linkpath" => self.target = Some(value.to_vec()),
                b"size" => self.size = Some(text()?.parse().ok()?),
                b"mtime" => self.modified = moment(text()?),
                b"GNU.sparse.realsize" => self.whole = Some(text()?.parse().ok()?),
                b"GNU.sparse.map" | b"GNU.sparse.offset" => self.is_odd = true,
                _ => {}
            }
        }
        Some(())
    }
}

/// The headers `raw` of one thing with another path, or another target, where there is one.
fn renamed(raw: &[u8], [path, target]: &[Option<Vec<u8>>; 2]) -> Option<Vec<u8>> {
    let (mut before, mut records, mut rest) = (Vec::new(), Vec::new(), raw);
    let own = loop {
        let (block, after) = rest.split_first_chunk::<BLOCK>()?;
        let kind = *block.get(156)?;
        if !b"xgLK".contains(&kind) {
            break block;
        }
        let size = number(block, 124..136)?;
        let (known, after) = after.split_at_checked((size + padding(size)) as usize)?;
        rest = after;
        match kind {
            b'x' => {
                let mut known = known.get(..size as usize)?;
                while !known.is_empty() {
                    let ([key, value], others) = first_record(known)?;
                    known = others;
                    match (key, path, target) {
                        (b"path", Some(_), _) | (b"linkpath", _, Some(_)) => {}
                        (b"GNU.sparse.name", Some(path), _) => record(&mut records, key, path),
                        _ => record(&mut records, key, value),
                    }
                }
            }
            b'L' if path.is_some() => {}
            b'K' if target.is_some() => {}
            _ => before.extend([&block[..], known].concat()),
        }
    };
    for (key, value) in [(&b"path"[..], path), (b"linkpath", target)] {
        if let Some(value) = value {
            record(&mut records, key, value);
        }
    }
    before.extend(extended(&records, 0));
    before.extend(own);
    Some(before)
}

/// `bytes` up to the first that is nothing.
fn until_none(mut bytes: Vec<u8>) -> Vec<u8> {
    let end = memchr::memchr(0, &bytes).unwrap_or(bytes.len());
    bytes.truncate(end);
    bytes
}

impl<R: Read> Reader<R> {
    pub(super) fn new(from: R) -> Self {
        Self {
            from,
            raw: Vec::new(),
            left: 0,
            padding: 0,
            parts: VecDeque::new(),
            at: 0,
            size: 0,
        }
    }

    /// The next thing in it. `None` at its end, which is read to the last byte, so that whoever
    /// writes it can end in peace.
    pub(super) fn next(&mut self) -> io::Result<Option<Entry>> {
        self.leave(self.left + self.padding)?;
        self.raw.clear();
        let mut known = Known::default();
        loop {
            let block = self.block()?;
            if block.iter().all(|byte| *byte == 0) {
                io::copy(&mut self.from, &mut io::sink())?;
                return Ok(None);
            }
            if !adds_up(&block) {
                return Err(damaged());
            }
            let size = number(&block, 124..136).ok_or_else(damaged)?;
            match block.get(156) {
                Some(b'x') => {
                    let more = self.known(size)?;
                    known.read(&more).ok_or_else(damaged)?;
                }
                // A name that is too long for the header after it, as GNU's writes one.
                Some(b'L') => known.path = Some(until_none(self.known(size)?)),
                Some(b'K') => known.target = Some(until_none(self.known(size)?)),
                // Nothing here reads what it says of the empty parts of a file.
                Some(b'S') => return Err(odd()),
                // For all that follow. Nothing of it matters here.
                Some(b'g') => drop(self.known(size)?),
                _ => return self.begin(&block, size, known).map(Some),
            }
        }
    }

    fn begin(&mut self, block: &[u8; BLOCK], size: u64, known: Known) -> io::Result<Entry> {
        if known.is_odd {
            return Err(odd());
        }
        let path = known.path.unwrap_or_else(|| {
            // GNU's own kind has something else there.
            let is_posix = block.get(257..263) == Some(b"ustar\0");
            let above = if is_posix { 345..500 } else { 0..0 };
            let (name, above) = (field(block, 0..100), field(block, above));
            let above = (!above.is_empty()).then_some([above, b"/"].concat());
            [&above.unwrap_or_default(), name].concat()
        });
        let target = known.target;
        let target = target.unwrap_or_else(|| field(block, 157..257).to_vec());
        let kind = match block.get(156) {
            Some(b'5') => Kind::Folder,
            Some(b'0' | b'7' | 0) if path.ends_with(b"/") => Kind::Folder,
            Some(b'0' | b'7' | 0) => Kind::File,
            Some(b'1') => Kind::Same(target),
            Some(b'2') => Kind::Link(target),
            _ => Kind::Other,
        };
        // Some say of others how long they would be, and nothing comes after them.
        let has_bytes = matches!(kind, Kind::File | Kind::Other);
        self.left = known.size.unwrap_or(if has_bytes { size } else { 0 });
        self.padding = padding(self.left);
        self.at = 0;
        self.parts.clear();
        if known.whole.is_some() {
            self.parts()?;
        } else {
            self.parts.push_back(0..self.left);
        }
        self.size = known.whole.unwrap_or(self.left);
        let mode = number(block, 100..108).unwrap_or(0o600);
        let plain = || {
            let seconds = number(block, 136..148)?;
            SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
        };
        let modified = known.modified.or_else(plain);
        Ok(Entry {
            path,
            kind,
            size: self.size,
            modified,
            is_fixed: mode & 0o200 == 0,
        })
    }

    /// Which parts of a file are stored: their number, and of each where it starts and how long it
    /// is, a number on each line, at the start of its bytes.
    fn parts(&mut self) -> io::Result<()> {
        let mut text: Vec<u8> = Vec::new();
        let mut taken = 0;
        let mut number = |reader: &mut Self| -> io::Result<u64> {
            loop {
                let rest = text.get(taken..).unwrap_or_default();
                if let Some(end) = memchr::memchr(b'\n', rest) {
                    let digits = rest.get(..end).and_then(|it| std::str::from_utf8(it).ok());
                    taken += end + 1;
                    return digits
                        .and_then(|digits| digits.parse().ok())
                        .ok_or_else(damaged);
                }
                reader.left = reader.left.checked_sub(BLOCK as u64).ok_or_else(damaged)?;
                text.extend(reader.block()?);
            }
        };
        for _ in 0..number(self)? {
            let (start, length) = (number(self)?, number(self)?);
            let end = start.checked_add(length).ok_or_else(damaged)?;
            self.parts.push_back(start..end);
        }
        Ok(())
    }

    fn block(&mut self) -> io::Result<[u8; BLOCK]> {
        let mut block = [0; BLOCK];
        self.from.read_exact(&mut block)?;
        self.raw.extend(block);
        Ok(block)
    }

    /// What is known of the next one, which takes `size` bytes.
    fn known(&mut self, size: u64) -> io::Result<Vec<u8>> {
        if size > MOST_KNOWN {
            return Err(damaged());
        }
        let mut known = vec![0; (size + padding(size)) as usize];
        self.from.read_exact(&mut known)?;
        self.raw.extend(&known);
        known.truncate(size as usize);
        Ok(known)
    }

    fn leave(&mut self, bytes: u64) -> io::Result<()> {
        let left = io::copy(&mut (&mut self.from).take(bytes), &mut io::sink())?;
        if left == bytes {
            Ok(())
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }

    /// Writes the last thing and its bytes to `to` as they are, but for the path and the target in
    /// `new`. `step` is asked now and then whether to go on.
    pub(super) fn pass_on(
        &mut self,
        to: &mut impl Write,
        new: &[Option<Vec<u8>>; 2],
        mut step: impl FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        if new.iter().any(Option::is_some) {
            to.write_all(&renamed(&self.raw, new).ok_or_else(damaged)?)?;
        } else {
            to.write_all(&self.raw)?;
        }
        let mut left = self.left + self.padding;
        (self.left, self.padding) = (0, 0);
        let mut chunk = vec![0; 64 << 10];
        while left > 0 {
            step()?;
            let most = left.min(chunk.len() as u64) as usize;
            let chunk = chunk.get_mut(..most).unwrap_or_default();
            self.from.read_exact(chunk)?;
            to.write_all(chunk)?;
            left -= most as u64;
        }
        Ok(())
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.parts.front().is_some_and(|part| self.at >= part.end) {
            self.parts.pop_front();
        }
        let part = self.parts.front().cloned();
        let part = part.unwrap_or(self.size..self.size);
        let is_empty = self.at < part.start;
        let end = if is_empty { part.start } else { part.end };
        let most = end.min(self.size).saturating_sub(self.at);
        let most = most.min(into.len() as u64) as usize;
        let into = into.get_mut(..most).unwrap_or_default();
        if into.is_empty() {
            return Ok(0);
        }
        let read = if is_empty {
            into.fill(0);
            most
        } else {
            let read = (&mut self.from).take(self.left).read(into)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.left -= read as u64;
            read
        };
        self.at += read as u64;
        Ok(read)
    }
}

/// "30 mtime=1798317643.149230818\n", whose number counts itself.
fn record(into: &mut Vec<u8>, key: &[u8], value: &[u8]) {
    let rest = key.len() + value.len() + 3;
    let mut length = rest + 1;
    while length != rest + length.to_string().len() {
        length = rest + length.to_string().len();
    }
    into.extend(format!("{length} ").as_bytes());
    into.extend([key, b"=", value, b"\n"].concat());
}

fn block(names: [&[u8]; 2], kind: u8, mode: u32, size: u64, seconds: u64) -> [u8; BLOCK] {
    let [name, target] = names;
    let mut block = [0; BLOCK];
    let mut put = |at: usize, bytes: &[u8]| {
        for (to, from) in block.iter_mut().skip(at).zip(bytes) {
            *to = *from;
        }
    };
    put(0, name.get(..100).unwrap_or(name));
    put(100, format!("{mode:07o}").as_bytes());
    put(108, b"0000000");
    put(116, b"0000000");
    put(124, format!("{size:011o}").as_bytes());
    put(136, format!("{:011o}", seconds.min(LARGE - 1)).as_bytes());
    // The sum is of a block with spaces in its place.
    put(148, b"        ");
    put(156, &[kind]);
    put(157, target.get(..100).unwrap_or(target));
    put(257, b"ustar\x0000");
    let sum: u32 = block.iter().copied().map(u32::from).sum();
    let sum = format!("{sum:06o}\0 ");
    for (to, from) in block.iter_mut().skip(148).zip(sum.bytes()) {
        *to = from;
    }
    block
}

/// What tells `records` of the thing after it.
fn extended(records: &[u8], seconds: u64) -> Vec<u8> {
    let length = records.len() as u64;
    let head = block([b"PaxHeader", b""], b'x', 0o644, length, seconds);
    [&head[..], records, fill(length)].concat()
}

/// Writes one, thing by thing.
pub(super) struct Writer<W: Write>(pub(super) W);

impl<W: Write> Writer<W> {
    /// Adds `entry` with its bytes. Says how many there were.
    pub(super) fn add(
        &mut self,
        state: &State,
        entry: &Entry,
        from: &mut dyn Read,
    ) -> io::Result<u64> {
        self.0.write_all(&header(entry))?;
        if entry.kind != Kind::File {
            return Ok(0);
        }
        let mut from = from;
        let written = pour(state, &mut from, &mut self.0, |bytes| {
            count(state, bytes);
            Ok(())
        })?;
        self.0.write_all(fill(entry.size))?;
        Ok(written)
    }

    /// Writes its end, and gives back what it was written to.
    pub(super) fn finish(mut self) -> io::Result<W> {
        self.0.write_all(END)?;
        self.0.flush()?;
        Ok(self.0)
    }
}

/// The headers of `entry`. Its bytes and [`fill`] come after them.
pub(super) fn header(entry: &Entry) -> Vec<u8> {
    let (kind, target) = match &entry.kind {
        Kind::File | Kind::Other => (b'0', &[][..]),
        Kind::Folder => (b'5', &[][..]),
        Kind::Link(target) => (b'2', target.as_slice()),
        Kind::Same(other) => (b'1', other.as_slice()),
    };
    let mut known = Vec::new();
    record(&mut known, b"path", &entry.path);
    if !target.is_empty() {
        record(&mut known, b"linkpath", target);
    }
    if entry.size >= LARGE {
        record(&mut known, b"size", entry.size.to_string().as_bytes());
    }
    let mut seconds = 0;
    if let Some(modified) = entry.modified {
        let since = modified.duration_since(SystemTime::UNIX_EPOCH);
        let (minus, length) = match &since {
            Ok(length) => ("", *length),
            Err(before) => ("-", before.duration()),
        };
        let text = format!("{minus}{}.{:09}", length.as_secs(), length.subsec_nanos());
        record(&mut known, b"mtime", text.as_bytes());
        seconds = since.map_or(0, |length| length.as_secs());
    }
    let mode = match (entry.kind == Kind::Folder, entry.is_fixed) {
        (true, _) => 0o755,
        (false, false) => 0o644,
        (false, true) => 0o444,
    };
    let mut header = extended(&known, seconds);
    let size = if entry.size < LARGE { entry.size } else { 0 };
    header.extend(block([&entry.path, target], kind, mode, size, seconds));
    header
}

/// What comes after `size` bytes.
pub(super) fn fill(size: u64) -> &'static [u8] {
    END.get(..padding(size) as usize).unwrap_or_default()
}

/// What comes after the last.
pub(super) const END: &[u8] = &[0; 2 * BLOCK];

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, kind: Kind, text: &str) -> Entry {
        Entry {
            path: path.into(),
            kind,
            size: text.len() as u64,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::new(1_798_317_643, 149_230_800)),
            is_fixed: false,
        }
    }

    #[test]
    fn what_is_written_is_read() {
        let long = "日本/".repeat(90) + "🎉.txt";
        let mut old = entry("old", Kind::File, "");
        old.modified = SystemTime::UNIX_EPOCH.checked_sub(Duration::from_millis(1500));
        old.is_fixed = true;
        let all = [
            (entry(&long, Kind::File, "party"), "party"),
            (entry("d", Kind::Folder, ""), ""),
            (entry("link", Kind::Link("d/ß".into()), ""), ""),
            (entry("same", Kind::Same(long.clone().into()), ""), ""),
            (old, ""),
        ];
        let mut tar = Vec::new();
        for (entry, text) in &all {
            tar.extend(header(entry));
            tar.extend(text.as_bytes());
            tar.extend(fill(entry.size));
        }
        tar.extend(END);
        let mut reader = Reader::new(&tar[..]);
        for (entry, text) in &all {
            assert_eq!(reader.next().unwrap().as_ref(), Some(entry));
            let mut read = String::new();
            reader.read_to_string(&mut read).unwrap();
            assert_eq!(read, *text);
        }
        assert_eq!(reader.next().unwrap(), None);
        // Passed on, it is the same.
        let (mut reader, mut passed) = (Reader::new(&tar[..]), Vec::new());
        while reader.next().unwrap().is_some() {
            reader
                .pass_on(&mut passed, &[None, None], || Ok(()))
                .unwrap();
        }
        passed.extend(END);
        assert!(passed == tar);
        // One that ends too soon is no whole one, wherever that is.
        for length in (0..tar.len() - END.len()).step_by(100) {
            let mut reader = Reader::new(&tar[..length]);
            let mut read = || -> io::Result<()> {
                while reader.next()?.is_some() {
                    io::copy(&mut reader, &mut io::sink())?;
                }
                Ok(())
            };
            assert!(read().is_err(), "{length}");
        }
    }

    #[test]
    fn a_file_with_holes_is_whole() {
        let mut known = Vec::new();
        for (key, value) in [
            ("GNU.sparse.major", "1"),
            ("GNU.sparse.minor", "0"),
            ("GNU.sparse.name", "holes"),
            ("GNU.sparse.realsize", "9"),
            ("path", "GNUSparseFile.0/holes"),
        ] {
            record(&mut known, key.as_bytes(), value.as_bytes());
        }
        let map = b"2\n2\n3\n7\n1\n";
        let size = known.len() as u64;
        let mut tar = block([b"x", b""], b'x', 0o644, size, 0).to_vec();
        tar.extend(&known);
        tar.extend(fill(size));
        tar.extend(block([b"other", b""], b'0', 0o644, 512 + 4, 0));
        tar.extend(map);
        tar.extend(fill(map.len() as u64));
        tar.extend(b"abcd");
        tar.extend(fill(4));
        tar.extend(END);
        let mut reader = Reader::new(&tar[..]);
        let read = reader.next().unwrap().unwrap();
        assert_eq!((read.path.as_slice(), read.size), (&b"holes"[..], 9));
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"\0\0abc\0\0d\0");
        assert_eq!(reader.next().unwrap(), None);
    }

    /// As other programs write them: a name too long for its header is in one of GNU's own before
    /// it, and the oldest have no word of what kind they are.
    #[test]
    fn tars_of_others_are_read_and_written_again_by_other_names() {
        let long = "d/".repeat(80) + "ß.txt";
        let one = |names: [&[u8]; 2], kind: u8, magic: &[u8; 8], text: &[u8]| {
            let mut head = block(names, kind, 0o600, text.len() as u64, 5);
            head[257..265].copy_from_slice(magic);
            head[148..156].fill(b' ');
            let sum: u32 = head.iter().copied().map(u32::from).sum();
            head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            [&head[..], text, fill(text.len() as u64)].concat()
        };
        let (gnu, old) = (b"ustar  \0", &[0; 8]);
        let known = [long.as_bytes(), b"\0"].concat();
        let mut tar = one([b"././@LongLink", b""], b'L', gnu, &known);
        tar.extend(one([&long.as_bytes()[..100], b""], b'0', gnu, b"text"));
        tar.extend(one([b"same", b"old"], b'1', old, b""));
        tar.extend(one([b"old", b""], 0, old, b"more"));
        tar.extend(END);
        let read = |tar: &[u8]| {
            let (mut reader, mut all) = (Reader::new(tar), Vec::new());
            while let Some(entry) = reader.next().unwrap() {
                let mut text = String::new();
                reader.read_to_string(&mut text).unwrap();
                let target = match entry.kind {
                    Kind::Same(target) => String::from_utf8(target).unwrap(),
                    _ => text,
                };
                all.push((String::from_utf8(entry.path).unwrap(), target));
            }
            all
        };
        let texts = [(long.as_str(), "text"), ("same", "old"), ("old", "more")];
        assert_eq!(read(&tar), texts.map(|(a, b)| (a.into(), b.into())));
        // All of them by other names, and what is the same as another still is.
        let (mut reader, mut passed) = (Reader::new(&tar[..]), Vec::new());
        for new in [["日本", ""], ["same", "new"], ["new", ""]] {
            reader.next().unwrap().unwrap();
            let new = new.map(|it| (!it.is_empty()).then(|| it.as_bytes().to_vec()));
            reader.pass_on(&mut passed, &new, || Ok(())).unwrap();
        }
        passed.extend(END);
        let texts = [("日本", "text"), ("same", "new"), ("new", "more")];
        assert_eq!(read(&passed), texts.map(|(a, b)| (a.into(), b.into())));
    }

    #[test]
    fn a_tar_that_lies_is_only_refused() {
        let mut huge = header(&entry("a", Kind::File, "text"));
        huge.extend(b"text");
        for at in 0..huge.len() {
            for byte in [0, b'9', b' ', 0xff] {
                let mut tar = huge.clone();
                tar[at] = byte;
                let mut reader = Reader::new(&tar[..]);
                while let Ok(Some(_)) = reader.next() {
                    let _ = io::copy(&mut (&mut reader).take(1 << 20), &mut io::sink());
                }
            }
        }
    }
}
