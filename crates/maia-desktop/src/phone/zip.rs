//! Writes a zip into something that only goes forward, such as a connection.
//!
//! How long a file gets packed and what its sum is come after it, and once more in the list at
//! the end, which is what most programs read.

use std::io::{self, Read, Write};
use std::time::SystemTime;

use maia_base::time;
use rune_deflate::{Crc32, Encoder, Format};

/// What is packed at once. It is in memory twice.
const CHUNK: usize = 512 << 10;
/// Quicker than a wireless network, and photos and films get no smaller by more.
const LEVEL: u8 = 1;
/// Sizes and places from here on need eight bytes. A file may get a little longer when packed.
const LARGE: u64 = 0xF000_0000;

/// One thing that goes in.
pub(super) struct Entry<'a> {
    /// Its path within, with `/` between the parts.
    pub(super) name: &'a [u8],
    pub(super) kind: Kind,
    /// Who may do what with it, in the nine bits of Unix.
    pub(super) mode: u32,
    pub(super) changed: SystemTime,
    /// The bytes it has at most.
    pub(super) size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    Folder,
    /// Its content is where it leads.
    Link,
}

/// A zip that is being written.
pub(super) struct Zip<W> {
    to: Counted<W>,
    list: Vec<u8>,
    count: u64,
}

/// Counts what is written.
struct Counted<W> {
    to: W,
    count: u64,
}

impl<W: Write> Write for Counted<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.to.write(bytes)?;
        self.count += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// The numbers of a zip have their lowest byte first.
fn put16(out: &mut Vec<u8>, numbers: &[u16]) {
    out.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
}

fn put32(out: &mut Vec<u8>, numbers: &[u32]) {
    out.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
}

fn put64(out: &mut Vec<u8>, numbers: &[u64]) {
    out.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
}

/// `number`, or what says that it is among the numbers of eight bytes.
fn short(number: u64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// The time and the day as MS-DOS had them: on the clock of the person, in steps of two seconds.
fn clock(changed: SystemTime) -> [u16; 2] {
    let at = time::local(time::seconds(changed));
    let Ok(year @ 0..=127) = u32::try_from(at.year - 1980) else {
        return [0, 1 << 5 | 1];
    };
    let of_day = at.hour << 11 | at.minute << 5 | (at.second / 2).min(29);
    let day = year << 9 | at.month << 5 | at.day;
    [of_day, day].map(|half| u16::try_from(half).unwrap_or(0))
}

impl<W: Write> Zip<W> {
    pub(super) fn new(to: W) -> Self {
        Self {
            to: Counted { to, count: 0 },
            list: Vec::new(),
            count: 0,
        }
    }

    /// Adds `entry` with all that `content` has.
    pub(super) fn add(&mut self, entry: &Entry<'_>, content: &mut impl Read) -> io::Result<()> {
        let too_long = |_| io::Error::from(io::ErrorKind::InvalidInput);
        let name_length = u16::try_from(entry.name.len()).map_err(too_long)?;
        let at = self.to.count;
        let is_folder = entry.kind == Kind::Folder;
        let is_large = entry.size >= LARGE;
        // Names in UTF-8 say so. The size of what is not a folder comes after it.
        let is_utf8 = std::str::from_utf8(entry.name).is_ok();
        let flags = u16::from(is_utf8) << 11 | u16::from(!is_folder) << 3;
        let method = if is_folder { 0 } else { 8 };
        let [of_day, day] = clock(entry.changed);
        // The moment itself, whatever the clock of the other computer says.
        let mut moment = Vec::new();
        if let Ok(seconds) = i32::try_from(time::seconds(entry.changed)) {
            put16(&mut moment, &[0x5455, 5]);
            moment.push(1);
            moment.extend(seconds.to_le_bytes());
        }

        let mut head = Vec::new();
        put32(&mut head, &[0x0403_4B50]);
        put16(&mut head, &[version(is_large), flags, method, of_day, day]);
        let unknown = if is_large { u32::MAX } else { 0 };
        put32(&mut head, &[0, unknown, unknown]);
        let mut extra = moment.clone();
        if is_large {
            put16(&mut extra, &[1, 16]);
            put64(&mut extra, &[0, 0]);
        }
        put16(&mut head, &[name_length, length(&extra)]);
        head.extend_from_slice(entry.name);
        head.extend(extra);
        self.to.write_all(&head)?;

        let (mut sum, mut size, mut packed) = (0, 0, 0);
        if !is_folder {
            let from = self.to.count;
            (sum, size) = self.pack(content)?;
            packed = self.to.count - from;
            let mut after = Vec::new();
            put32(&mut after, &[0x0807_4B50, sum]);
            if is_large {
                put64(&mut after, &[packed, size]);
            } else {
                put32(&mut after, &[short(packed), short(size)]);
            }
            self.to.write_all(&after)?;
        }

        let is_large = is_large || at >= LARGE;
        let mut extra = moment;
        if is_large {
            put16(&mut extra, &[1, 24]);
            put64(&mut extra, &[size, packed, at]);
        }
        let said = |number| if is_large { u32::MAX } else { short(number) };
        let (kind, dos) = match entry.kind {
            Kind::File => (0o100_000, 0),
            Kind::Folder => (0o040_000, 0x10),
            Kind::Link => (0o120_000, 0),
        };
        let list = &mut self.list;
        put32(list, &[0x0201_4B50]);
        // Made on a Unix, which is what the mode is from.
        put16(list, &[3 << 8 | version(true), version(is_large)]);
        put16(list, &[flags, method, of_day, day]);
        put32(list, &[sum, said(packed), said(size)]);
        put16(list, &[name_length, length(&extra), 0, 0, 0]);
        put32(list, &[(kind | entry.mode) << 16 | dos, said(at)]);
        list.extend_from_slice(entry.name);
        list.extend(extra);
        self.count += 1;
        Ok(())
    }

    /// Packs all of `content`. Gives its sum and how long it was.
    fn pack(&mut self, content: &mut impl Read) -> io::Result<(u32, u64)> {
        let (mut sum, mut size) = (Crc32::new(), 0);
        let mut packer = Encoder::new(&mut self.to, Format::Raw, LEVEL);
        let mut chunk = Vec::with_capacity(CHUNK);
        loop {
            chunk.clear();
            let read = content.by_ref().take(CHUNK as u64).read_to_end(&mut chunk);
            if read? == 0 {
                packer.finish()?;
                return Ok((sum.finalize(), size));
            }
            sum.update(&chunk);
            size += chunk.len() as u64;
            packer.write_all(&chunk)?;
            // It keeps all it is given until then.
            packer.flush()?;
        }
    }

    /// Ends the zip with the list of what is in it.
    pub(super) fn finish(mut self) -> io::Result<()> {
        let (at, length) = (self.to.count, self.list.len() as u64);
        let mut end = self.list;
        if at >= LARGE || length >= LARGE || self.count >= u64::from(u16::MAX) {
            put32(&mut end, &[0x0606_4B50]);
            put64(&mut end, &[44]);
            put16(&mut end, &[3 << 8 | version(true), version(true)]);
            put32(&mut end, &[0, 0]);
            put64(&mut end, &[self.count, self.count, length, at]);
            // Where that is, as it is found from the end.
            put32(&mut end, &[0x0706_4B50, 0]);
            put64(&mut end, &[at + length]);
            put32(&mut end, &[1]);
        }
        let count = u16::try_from(self.count).unwrap_or(u16::MAX);
        put32(&mut end, &[0x0605_4B50]);
        put16(&mut end, &[0, 0, count, count]);
        put32(&mut end, &[short(length), short(at)]);
        put16(&mut end, &[0]);
        self.to.write_all(&end)?;
        self.to.flush()
    }
}

/// The version of the format that is needed to read it.
fn version(is_large: bool) -> u16 {
    if is_large { 45 } else { 20 }
}

/// How long the extra parts of an entry are: a few dozen bytes.
fn length(extra: &[u8]) -> u16 {
    u16::try_from(extra.len()).unwrap_or(0)
}
