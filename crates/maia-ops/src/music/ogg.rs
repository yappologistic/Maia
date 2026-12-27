//! The tags of an Ogg file. They are the second packet of the sound in it, before the sound itself.
//! Every page of that is carried over as it is, and only counted anew when the tags take more or
//! fewer pages than before: programs that write it anew do not all cut it the same.

use std::io::{self, Read, Write};
use std::sync::LazyLock;

use super::tags::Tag;

/// The most that stands before the sound. The tags may have pictures among them.
const MOST: usize = 64 << 20;
/// The most pieces in a page, and the length of a whole one.
const PIECES: usize = 255;

/// Of the flags of a page: it begins in the middle of a packet, it is the first of its stream, and
/// it is the last.
const GOES_ON: u8 = 1;
const FIRST: u8 = 2;
const LAST: u8 = 4;
/// The time of a page in which no packet ends.
const NO_TIME: u64 = u64::MAX;

fn wrong(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text)
}

fn damaged() -> io::Error {
    wrong("it is damaged")
}

/// A page, of which a file is made.
#[derive(Debug, Default)]
struct Page {
    flags: u8,
    time: u64,
    stream: u32,
    number: u32,
    /// The lengths of the pieces in it. One that is shorter than a whole one ends a packet.
    pieces: Vec<u8>,
    body: Vec<u8>,
}

impl Page {
    /// The next one of `from`, `None` at its end.
    fn next(from: &mut impl Read) -> io::Result<Option<Self>> {
        let mut head = Vec::with_capacity(27);
        from.by_ref().take(27).read_to_end(&mut head)?;
        if head.is_empty() {
            return Ok(None);
        }
        let mut rest = head.as_slice();
        if take(&mut rest, 5)? != b"OggS\0" {
            return Err(damaged());
        }
        let [flags] = array(&mut rest)?;
        let time = u64::from_le_bytes(array(&mut rest)?);
        let [stream, number, sum] = [
            u32::from_le_bytes(array(&mut rest)?),
            u32::from_le_bytes(array(&mut rest)?),
            u32::from_le_bytes(array(&mut rest)?),
        ];
        let [count] = array(&mut rest)?;
        let mut pieces = vec![0; usize::from(count)];
        from.read_exact(&mut pieces)?;
        let length = pieces.iter().map(|piece| usize::from(*piece)).sum();
        let mut body = vec![0; length];
        from.read_exact(&mut body)?;
        let page = Self {
            flags,
            time,
            stream,
            number,
            pieces,
            body,
        };
        // A new sum would hide what is wrong with it.
        if checksum(&[&page.head(0), &page.body]) != sum {
            return Err(damaged());
        }
        Ok(Some(page))
    }

    fn head(&self, sum: u32) -> Vec<u8> {
        let mut head = b"OggS\0".to_vec();
        head.push(self.flags);
        head.extend(self.time.to_le_bytes());
        head.extend(self.stream.to_le_bytes());
        head.extend(self.number.to_le_bytes());
        head.extend(sum.to_le_bytes());
        head.push(self.pieces.len() as u8);
        head.extend(&self.pieces);
        head
    }

    fn write(&self, to: &mut impl Write) -> io::Result<()> {
        let sum = checksum(&[&self.head(0), &self.body]);
        to.write_all(&self.head(sum))?;
        to.write_all(&self.body)
    }

    fn ends_a_packet(&self) -> bool {
        self.pieces.last().is_some_and(|last| *last < u8::MAX)
    }
}

/// The checksum of pages: CRC-32 as it stands in the book, from nothing, with no bits turned.
fn checksum(parts: &[&[u8]]) -> u32 {
    /// What each byte does to it.
    static TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|byte| {
            (0..8).fold((byte as u32) << 24, |sum, _| {
                let divided = if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 };
                sum << 1 ^ divided
            })
        })
    });
    let table = &*TABLE;
    let bytes = parts.iter().copied().flatten();
    bytes.fold(0, |sum, byte| {
        let at = usize::from((sum >> 24) as u8 ^ byte);
        sum << 8 ^ table.get(at).copied().unwrap_or_default()
    })
}

fn take<'a>(from: &mut &'a [u8], length: usize) -> io::Result<&'a [u8]> {
    let (taken, rest) = from.split_at_checked(length).ok_or_else(damaged)?;
    *from = rest;
    Ok(taken)
}

fn array<const N: usize>(from: &mut &[u8]) -> io::Result<[u8; N]> {
    let (taken, rest) = from.split_first_chunk().ok_or_else(damaged)?;
    *from = rest;
    Ok(*taken)
}

/// What the sound is in. The tags are the same in all, but not what stands before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sound {
    Vorbis,
    Opus,
    Flac,
    Speex,
}

impl Sound {
    /// The one whose stream begins so.
    fn of(first: &[u8]) -> Option<Self> {
        let known: [(&[u8], Self); 4] = [
            (b"\x01vorbis", Self::Vorbis),
            (b"OpusHead", Self::Opus),
            (b"\x7fFLAC", Self::Flac),
            (b"Speex   ", Self::Speex),
        ];
        let known = known
            .into_iter()
            .find(|(start, _)| first.starts_with(start));
        known.map(|(_, sound)| sound)
    }

    /// The packet of the tags with these changes. What it has besides stays.
    fn changed(self, packet: &[u8], changes: &[(Tag, String)]) -> io::Result<Vec<u8>> {
        let mut rest = packet;
        let start = match self {
            Self::Vorbis => take(&mut rest, 7)?,
            Self::Opus => take(&mut rest, 8)?,
            Self::Flac => take(&mut rest, 4)?,
            Self::Speex => &[],
        };
        let is_right = match self {
            Self::Vorbis => start == b"\x03vorbis",
            Self::Opus => start == b"OpusTags",
            // The kind of the block; the bit before says whether it is the last.
            Self::Flac => start.first().is_some_and(|kind| kind & 0x7f == 4),
            Self::Speex => true,
        };
        if !is_right {
            return Err(damaged());
        }
        let mut new = start.to_vec();
        with_changes(&mut rest, changes, &mut new)?;
        new.extend(rest);
        if self == Self::Flac {
            // The three bytes after the kind say how long it is.
            let length = u32::try_from(new.len() - 4).ok().filter(|it| it >> 24 == 0);
            let length = length.ok_or_else(|| wrong("that is too much for its tags"))?;
            let [_, bytes @ ..] = length.to_be_bytes();
            if let Some(place) = new.get_mut(1..4) {
                place.copy_from_slice(&bytes);
            }
        }
        Ok(new)
    }
}

/// Reads the name of a program and a list of "NAME=value", each with its length before it, and
/// writes them with the changes.
fn with_changes(from: &mut &[u8], changes: &[(Tag, String)], to: &mut Vec<u8>) -> io::Result<()> {
    let text = |from: &mut &[u8]| -> io::Result<Vec<u8>> {
        let length = u32::from_le_bytes(array(from)?) as usize;
        take(from, length).map(<[u8]>::to_vec)
    };
    let program = text(from)?;
    let count = u32::from_le_bytes(array(from)?);
    let mut lines = Vec::new();
    for _ in 0..count {
        lines.push(text(from)?);
    }
    for (tag, value) in changes {
        let is_it = |line: &Vec<u8>| {
            let name = line.split(|byte| *byte == b'=').next();
            name.and_then(|name| str::from_utf8(name).ok())
                .and_then(Tag::of)
                == Some(*tag)
        };
        let at = lines.iter().position(is_it).unwrap_or(lines.len());
        lines.retain(|line| !is_it(line));
        if !value.is_empty() {
            let line = format!("{}={value}", tag.key_in_ogg());
            lines.insert(at.min(lines.len()), line.into_bytes());
        }
    }
    let mut put = |bytes: &[u8]| {
        to.extend((bytes.len() as u32).to_le_bytes());
        to.extend(bytes);
    };
    put(&program);
    let (count, mut all) = (lines.len() as u32, Vec::new());
    for line in &lines {
        all.extend((line.len() as u32).to_le_bytes());
        all.extend(line);
    }
    to.extend(count.to_le_bytes());
    to.extend(all);
    Ok(())
}

/// The pages at the start of the sound that hold the tags, and whatever else is in them.
#[derive(Debug, Default)]
struct Start {
    pages: Vec<Page>,
    packets: Vec<Vec<u8>>,
    /// The packet that is not over.
    begun: Vec<u8>,
}

impl Start {
    /// Takes one more. Says whether the tags are whole, and no packet is only half there.
    fn take(&mut self, page: Page) -> io::Result<bool> {
        if page.time != 0 && page.time != NO_TIME {
            // There is sound in it, which would lose its time.
            return Err(wrong("its tags are not where they should be"));
        }
        let mut rest = page.body.as_slice();
        for piece in &page.pieces {
            self.begun.extend(take(&mut rest, usize::from(*piece))?);
            if *piece < u8::MAX {
                self.packets.push(std::mem::take(&mut self.begun));
            }
        }
        let is_whole = page.ends_a_packet();
        self.pages.push(page);
        let length = self.pages.iter().map(|page| page.body.len()).sum::<usize>();
        if length > MOST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(is_whole)
    }

    /// The packets in new pages, which are numbered on from the first of the old ones.
    fn laid_out(&self) -> Vec<Page> {
        let first = self.pages.first().map_or(0, |page| page.number);
        let stream = self.pages.first().map_or(0, |page| page.stream);
        let mut pieces = Vec::new();
        for packet in &self.packets {
            for piece in packet.chunks(PIECES) {
                pieces.push((piece.len() as u8, piece));
            }
            if packet.len().is_multiple_of(PIECES) {
                pieces.push((0, &[]));
            }
        }
        let mut goes_on = false;
        let mut pages: Vec<Page> = Vec::new();
        for (number, inside) in (first..).zip(pieces.chunks(PIECES)) {
            let has_end = inside.iter().any(|(length, _)| *length < u8::MAX);
            let page = Page {
                flags: if goes_on { GOES_ON } else { 0 },
                time: if has_end { 0 } else { NO_TIME },
                stream,
                number,
                pieces: inside.iter().map(|(length, _)| *length).collect(),
                body: inside
                    .iter()
                    .flat_map(|(_, piece)| *piece)
                    .copied()
                    .collect(),
            };
            goes_on = !page.ends_a_packet();
            pages.push(page);
        }
        if let Some((last, old)) = pages.last_mut().zip(self.pages.last()) {
            last.flags |= old.flags & LAST;
        }
        pages
    }
}

/// Writes the Ogg file `from` to `to` with these changes to the tags of the first sound in it.
/// `go_on` is asked before each page.
pub(super) fn write(
    from: &mut impl Read,
    to: &mut impl Write,
    changes: &[(Tag, String)],
    go_on: &dyn Fn() -> io::Result<()>,
) -> io::Result<()> {
    let mut sound = None;
    let mut start = Start::default();
    // Each stream begins with a page of its own, before any has a second one.
    let (stream, kind) = loop {
        go_on()?;
        let page = Page::next(from)?.ok_or_else(damaged)?;
        if sound.is_none() && page.flags & FIRST != 0 {
            sound = Sound::of(&page.body).map(|kind| (page.stream, kind));
        }
        match sound {
            Some(sound) if page.flags & FIRST == 0 && page.stream == sound.0 => {
                if start.take(page)? {
                    break sound;
                }
            }
            None if page.flags & FIRST == 0 => {
                return Err(wrong("tags can't be written into this kind of sound"));
            }
            _ => page.write(to)?,
        }
    };
    if let Some(tags) = start.packets.first_mut() {
        *tags = kind.changed(tags, changes)?;
    }
    let pages = start.laid_out();
    for page in &pages {
        page.write(to)?;
    }
    let more = (pages.len() as u32).wrapping_sub(start.pages.len() as u32);
    let mut is_over = false;
    while let Some(mut page) = Page::next(from)? {
        go_on()?;
        if page.stream == stream && !is_over {
            page.number = page.number.wrapping_add(more);
            // Another may follow, which is counted from nothing again.
            is_over = page.flags & LAST != 0;
        }
        page.write(to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "NAME=value" lines as they stand in a file, after the name of the program.
    fn list(lines: &[&[u8]]) -> Vec<u8> {
        let mut list = [&3_u32.to_le_bytes()[..], b"lib"].concat();
        list.extend((lines.len() as u32).to_le_bytes());
        for line in lines {
            list.extend((line.len() as u32).to_le_bytes());
            list.extend(*line);
        }
        list
    }

    fn page(number: u32, flags: u8, time: u64, packets: &[&[u8]]) -> Vec<Page> {
        let first = Page {
            stream: 7,
            number,
            ..Page::default()
        };
        let start = Start {
            pages: vec![first],
            packets: packets.iter().map(|packet| packet.to_vec()).collect(),
            begun: Vec::new(),
        };
        let mut pages = start.laid_out();
        for page in &mut pages {
            page.flags |= flags;
            if time != 0 {
                page.time = time;
            }
        }
        pages
    }

    fn file(pages: impl IntoIterator<Item = Page>) -> Vec<u8> {
        let mut file = Vec::new();
        for page in pages {
            page.write(&mut file).unwrap();
        }
        file
    }

    fn pages(mut file: &[u8]) -> Vec<Page> {
        std::iter::from_fn(|| Page::next(&mut file).unwrap()).collect()
    }

    fn changed(file: &[u8], changes: &[(Tag, &str)]) -> io::Result<Vec<u8>> {
        let changes = changes
            .iter()
            .map(|(tag, value)| (*tag, (*value).to_owned()));
        let mut to = Vec::new();
        let changes: Vec<_> = changes.collect();
        write(&mut &*file, &mut to, &changes, &|| Ok(())).map(|()| to)
    }

    /// Vorbis with these tags, then the page of another stream, the sound, and a second song.
    fn song(tags: &[&[u8]]) -> Vec<u8> {
        let tags = [&b"\x03vorbis"[..], &list(tags), b"\x01"].concat();
        let setup = [&b"\x05vorbis"[..], &[9; 5000]].concat();
        let mut all = page(0, FIRST, 0, &[b"\x01vorbis and more"]);
        let mut other = page(0, FIRST, 0, &[b"fishead\0"]);
        other[0].stream = 8;
        all.extend(other);
        all.extend(page(1, 0, 0, &[&tags, &setup]));
        let next = all.last().unwrap().number + 1;
        all.extend(page(next, 0, 4096, &[&[1; 300], &[2; 255], &[3; 20]]));
        let mut other = page(1, 0, 11, &[b"other"]);
        other[0].stream = 8;
        all.extend(other);
        all.extend(page(next + 1, LAST, 9000, &[&[4; 700]]));
        all.extend(page(0, FIRST, 0, &[b"\x01vorbis once more"]));
        file(all)
    }

    #[test]
    fn only_the_tags_change_and_the_pages_are_counted_on() {
        let kept: &[u8] = b"REPLAYGAIN_TRACK_GAIN=-3 dB";
        let tags: [&[u8]; 5] = [
            b"title=Old",
            kept,
            b"TITLE=Second",
            b"Track=1",
            b"no value \xff",
        ];
        let old = song(&tags);
        assert!(changed(&old, &[]).unwrap() == old);
        let new = [
            (Tag::Title, "Evening"),
            (Tag::Track, "4/9"),
            (Tag::Genre, ""),
        ];
        let wanted: [&[u8]; 4] = [b"TITLE=Evening", kept, b"TRACKNUMBER=4/9", b"no value \xff"];
        assert!(changed(&old, &new).unwrap() == song(&wanted));
        // Several pages more, and fewer again.
        for length in [100_000, 65_025 * 2 - 37, 65_025] {
            let long = "x".repeat(length);
            let more = changed(&old, &[(Tag::Title, &long)]).unwrap();
            let title = format!("TITLE={long}").into_bytes();
            assert!(
                more == song(&[&title, kept, b"Track=1", b"no value \xff"]),
                "{length}"
            );
            let ours = pages(&more).into_iter().filter(|page| page.stream == 7);
            let numbers: Vec<_> = ours.map(|page| page.number).collect();
            let count = numbers.len() as u32 - 1;
            assert_eq!(
                numbers,
                (0..count).chain([0]).collect::<Vec<_>>(),
                "{length}"
            );
            let back = changed(&more, &[(Tag::Title, "Old")]).unwrap();
            assert!(back == song(&[b"TITLE=Old", kept, b"Track=1", b"no value \xff"]));
        }
    }

    #[test]
    fn each_kind_of_sound_has_its_tags_in_its_own_way() {
        let (old, new) = (list(&[b"artist=A"]), list(&[b"ARTIST=Example"]));
        let flac = |tags: &[u8]| [&[0x84, 0, 0, tags.len() as u8][..], tags].concat();
        let speex = |tags: &[u8]| tags.to_vec();
        let opus = |tags: &[u8]| [b"OpusTags", tags, &[0; 40]].concat();
        for (first, old, new) in [
            (&b"OpusHead"[..], opus(&old), opus(&new)),
            (b"\x7fFLAC\x01", flac(&old), flac(&new)),
            (b"Speex   1", speex(&old), speex(&new)),
        ] {
            let whole = |tags: &[u8]| {
                let mut all = page(0, FIRST, 0, &[first]);
                all.extend(page(1, 0, 0, &[tags]));
                all.extend(page(2, LAST, 960, &[b"sound"]));
                file(all)
            };
            let made = changed(&whole(&old), &[(Tag::Artist, "Example")]).unwrap();
            assert!(made == whole(&new), "{first:?}");
        }
    }

    #[test]
    fn what_is_damaged_or_no_sound_is_refused() {
        let old = song(&[b"title=Old"]);
        let new = [(Tag::Title, "New")];
        for at in [3, 40, 90, old.len() / 2, old.len() - 1] {
            let mut bad = old.clone();
            bad[at] ^= 1;
            assert!(changed(&bad, &new).is_err(), "{at}");
        }
        for end in [0, 10, 60, 100, old.len() - 1] {
            assert!(changed(&old[..end], &new).is_err(), "{end}");
        }
        let mut film = page(0, FIRST, 0, &[b"\x80theora"]);
        film.extend(page(1, 0, 0, &[b"\x81theora"]));
        assert!(changed(&file(film), &new).is_err());
        // The sound begins in the page of the tags.
        let mut mixed = page(0, FIRST, 0, &[b"OpusHead"]);
        mixed.extend(page(
            1,
            0,
            960,
            &[&[&b"OpusTags"[..], &list(&[])].concat(), b"sound"],
        ));
        assert!(changed(&file(mixed), &new).is_err());
        let ends = || Err(io::ErrorKind::Interrupted.into());
        assert!(write(&mut &*old, &mut Vec::new(), &[], &ends).is_err());
    }
}
