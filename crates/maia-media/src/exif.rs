//! What a photo says about itself: which way up it is, when it was taken and where. Read from
//! the TIFF block that a JPEG, PNG, WebP or TIFF file carries.

use std::path::Path;

use maia_base::files;

/// How a picture is turned from the way it is stored to the way it is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    /// As it is stored.
    #[default]
    Upright,
    /// Left and right swapped.
    Mirrored,
    /// Upside down.
    HalfTurn,
    /// Top and bottom swapped.
    Flipped,
    /// Rows and columns swapped.
    Transposed,
    /// A quarter to the right.
    Right,
    /// Rows and columns swapped, then upside down.
    Transversed,
    /// A quarter to the left.
    Left,
}

impl Turn {
    /// The turn an orientation number stands for; anything but 1 to 8 is upright.
    pub(crate) fn from_number(number: u16) -> Self {
        match number {
            2 => Self::Mirrored,
            3 => Self::HalfTurn,
            4 => Self::Flipped,
            5 => Self::Transposed,
            6 => Self::Right,
            7 => Self::Transversed,
            8 => Self::Left,
            _ => Self::Upright,
        }
    }

    /// Whether width and height change places.
    pub fn lies(self) -> bool {
        matches!(
            self,
            Self::Transposed | Self::Right | Self::Transversed | Self::Left
        )
    }

    /// A stored size as it is shown.
    pub fn size(self, [width, height]: [u32; 2]) -> [u32; 2] {
        if self.lies() {
            [height, width]
        } else {
            [width, height]
        }
    }
}

/// The fields Maia shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Exif {
    /// Which way up it is.
    pub turn: Turn,
    /// Year, month, day, hour, minute and second as the camera's clock said, without a zone.
    pub taken: Option<[u32; 6]>,
    /// Latitude and longitude in degrees, south and west below zero.
    pub place: Option<(f64, f64)>,
}

/// The most entries of a list that are looked at. Cameras write a few dozen.
const MOST_ENTRIES: u16 = 512;
/// How much of a file is read for its EXIF: it is among the first things in a photo.
const START: u64 = 256 << 10;

/// Reads a TIFF block, with or without the `Exif\0\0` that a JPEG puts before it.
pub fn parse(block: &[u8]) -> Exif {
    let mut exif = Exif::default();
    let Some(tiff) = Tiff::new(block) else {
        return exif;
    };
    let (mut more, mut place) = (None, None);
    for entry in tiff.first_list() {
        match entry.tag {
            0x0112 => exif.turn = Turn::from_number(tiff.number(&entry).unwrap_or(1) as u16),
            0x0132 => exif.taken = tiff.text(&entry).as_deref().and_then(clock),
            0x8769 => more = tiff.u32(entry.value),
            0x8825 => place = tiff.u32(entry.value),
            _ => {}
        }
    }
    // When the photo was taken goes before when the file was changed.
    let taken = more.and_then(|at| {
        tiff.list(at as usize)
            .filter(|entry| entry.tag == 0x9003)
            .find_map(|entry| clock(&tiff.text(&entry)?))
    });
    exif.taken = taken.or(exif.taken);
    exif.place = place.and_then(|at| tiff.place(at as usize));
    exif
}

/// The small JPEG that a camera puts beside the photo.
pub(crate) fn thumbnail(block: &[u8]) -> Option<&[u8]> {
    let tiff = Tiff::new(block)?;
    let first = tiff.u32(4)? as usize;
    let count = usize::from(tiff.u16(first)?);
    let second = tiff.u32(first + 2 + count * ENTRY)? as usize;
    let (mut start, mut length) = (None, None);
    for entry in tiff.list(second) {
        match entry.tag {
            0x0201 => start = tiff.number(&entry),
            0x0202 => length = tiff.number(&entry),
            _ => {}
        }
    }
    let (start, length) = (start? as usize, length? as usize);
    let bytes = tiff.bytes.get(start..start.checked_add(length)?)?;
    bytes.starts_with(&[0xFF, 0xD8]).then_some(bytes)
}

/// `2024:06:01 14:03:22` as its six numbers. A blank or zeroed date is none.
fn clock(text: &str) -> Option<[u32; 6]> {
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok());
    let mut clock = [0; 6];
    for number in &mut clock {
        *number = numbers.next()??;
    }
    let [year, month, day, hour, minute, second] = clock;
    let sound = (1800..3000).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second <= 60;
    sound.then_some(clock)
}

/// Bytes of an entry in a list.
const ENTRY: usize = 12;

struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    /// Where the four bytes of its value are.
    value: usize,
}

struct Tiff<'a> {
    bytes: &'a [u8],
    little: bool,
}

impl<'a> Tiff<'a> {
    fn new(block: &'a [u8]) -> Option<Self> {
        let bytes = block.strip_prefix(b"Exif\0\0").unwrap_or(block);
        let little = bytes.starts_with(b"II");
        (little || bytes.starts_with(b"MM")).then_some(Self { bytes, little })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let two = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.little {
            u16::from_le_bytes(two)
        } else {
            u16::from_be_bytes(two)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let four = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.little {
            u32::from_le_bytes(four)
        } else {
            u32::from_be_bytes(four)
        })
    }

    fn first_list(&self) -> impl Iterator<Item = Entry> {
        // A list at the very end has no entries.
        self.list(self.u32(4).map_or(usize::MAX, |at| at as usize))
    }

    fn list(&self, at: usize) -> impl Iterator<Item = Entry> {
        let count = self.u16(at).unwrap_or(0).min(MOST_ENTRIES);
        (0..usize::from(count)).map_while(move |index| {
            let at = at + 2 + index * ENTRY;
            Some(Entry {
                tag: self.u16(at)?,
                kind: self.u16(at + 2)?,
                count: self.u32(at + 4)?,
                value: at + 8,
            })
        })
    }

    /// Where a value of `size` bytes is: in the entry when it fits, else where that points.
    fn value_at(&self, entry: &Entry, size: usize) -> Option<usize> {
        if size <= 4 {
            Some(entry.value)
        } else {
            self.u32(entry.value).map(|at| at as usize)
        }
    }

    fn number(&self, entry: &Entry) -> Option<u32> {
        match entry.kind {
            3 => self.u16(entry.value).map(u32::from),
            4 => self.u32(entry.value),
            _ => None,
        }
    }

    fn text(&self, entry: &Entry) -> Option<String> {
        if entry.kind != 2 {
            return None;
        }
        let length = entry.count as usize;
        let at = self.value_at(entry, length)?;
        let bytes = self.bytes.get(at..at.checked_add(length)?)?;
        let bytes = bytes.split(|&byte| byte == 0).next()?;
        Some(String::from_utf8_lossy(bytes).trim().to_owned())
    }

    /// Degrees, minutes and seconds, each as a fraction, as degrees.
    fn degrees(&self, entry: &Entry) -> Option<f64> {
        if entry.kind != 5 || entry.count != 3 {
            return None;
        }
        let at = self.value_at(entry, 24)?;
        let part = |index: usize| {
            let at = at + index * 8;
            let (above, below) = (self.u32(at)?, self.u32(at + 4)?);
            (below != 0).then(|| f64::from(above) / f64::from(below))
        };
        Some(part(0)? + part(1)? / 60.0 + part(2)? / 3600.0)
    }

    fn place(&self, at: usize) -> Option<(f64, f64)> {
        let (mut latitude, mut longitude) = (None, None);
        let (mut south, mut west) = (false, false);
        let says = |entry: &Entry, letter: char| {
            self.text(entry)
                .is_some_and(|text| text.starts_with(letter))
        };
        for entry in self.list(at) {
            match entry.tag {
                1 => south = says(&entry, 'S'),
                2 => latitude = self.degrees(&entry),
                3 => west = says(&entry, 'W'),
                4 => longitude = self.degrees(&entry),
                _ => {}
            }
        }
        let sign = |value: f64, below: bool| if below { -value } else { value };
        let place = (sign(latitude?, south), sign(longitude?, west));
        // A phone writes 0, 0 before it knows where it is.
        let sound = place.0.abs() <= 90.0 && place.1.abs() <= 180.0 && place != (0.0, 0.0);
        sound.then_some(place)
    }
}

/// The TIFF block in the first bytes of a picture.
pub fn block(bytes: &[u8]) -> Option<&[u8]> {
    match bytes {
        [0xFF, 0xD8, ..] => in_jpeg(bytes),
        [0x89, b'P', b'N', b'G', ..] => chunk(bytes, 8, *b"eXIf", false),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => chunk(bytes, 12, *b"EXIF", true),
        [b'I', b'I', b'*', 0, ..] | [b'M', b'M', 0, b'*', ..] => Some(bytes),
        _ => None,
    }
}

fn in_jpeg(bytes: &[u8]) -> Option<&[u8]> {
    let mut at = 2;
    loop {
        let &[0xFF, marker, high, low] = bytes.get(at..)?.first_chunk()? else {
            return None;
        };
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let end = at + 2 + usize::from(u16::from_be_bytes([high, low]));
        match marker {
            0xDA | 0xD9 => return None,
            0xE1 => {
                let body = bytes.get(at + 4..end)?;
                if body.starts_with(b"Exif\0\0") {
                    return Some(body);
                }
            }
            _ => {}
        }
        at = end;
    }
}

/// Finds a chunk by its name, in a PNG (`length name body check`) or a RIFF file
/// (`name length body`, padded to even).
fn chunk(bytes: &[u8], mut at: usize, wanted: [u8; 4], riff: bool) -> Option<&[u8]> {
    loop {
        let (first, rest) = bytes.get(at..)?.split_first_chunk::<4>()?;
        let (second, body) = rest.split_first_chunk::<4>()?;
        let (name, size) = if riff {
            (*first, u32::from_le_bytes(*second))
        } else {
            (*second, u32::from_be_bytes(*first))
        };
        let size = size as usize;
        if name == wanted {
            return body.get(..size);
        }
        // A chunk's name, its length, and its check or what makes it even.
        let around = if riff { 8 + (size & 1) } else { 12 };
        at = at.checked_add(size)?.checked_add(around)?;
    }
}

/// Reads what the photo at `path` says, from the start of the file.
pub fn read(path: &Path) -> Option<Exif> {
    let bytes = files::read_start(path, START)?;
    block(&bytes).map(parse)
}

/// A place for a person: `33.85980° S, 151.21120° E`.
pub fn place((latitude, longitude): (f64, f64)) -> String {
    format!(
        "{:.5}° {}, {:.5}° {}",
        latitude.abs(),
        if latitude < 0.0 { 'S' } else { 'N' },
        longitude.abs(),
        if longitude < 0.0 { 'W' } else { 'E' }
    )
}

/// The place on OpenStreetMap, marked, near enough to see the streets.
pub fn map_url((latitude, longitude): (f64, f64)) -> String {
    format!(
        "https://www.openstreetmap.org/?mlat={latitude:.6}&mlon={longitude:.6}\
         #map=16/{latitude:.6}/{longitude:.6}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, sample};

    #[test]
    fn a_camera_says_when_and_where() {
        let folder = Folder::new();
        let exif = read(&folder.file("camera.jpg", sample("camera.jpg"))).unwrap();
        assert_eq!(exif.turn, Turn::Right);
        assert_eq!(
            exif.taken,
            Some([2024, 6, 1, 14, 3, 22]),
            "not when it was changed"
        );
        let at = exif.place.unwrap();
        assert_eq!(place(at), "33.85980° S, 151.21120° E");
        assert!(map_url(at).contains("mlat=-33.859800&mlon=151.211200#map=16/"));
        assert_eq!(read(&folder.file("plain.jpg", sample("grey.jpg"))), None);
        assert_eq!(read(&folder), None);
    }

    #[test]
    fn the_block_is_found_in_every_kind_of_file() {
        let tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x03\0\0\0\0\0\0\0";
        assert_eq!(parse(tiff).turn, Turn::HalfTurn);
        assert_eq!(block(tiff), Some(&tiff[..]));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x01teXt?\0\0\0\0".to_vec();
        png.extend((tiff.len() as u32).to_be_bytes());
        png.extend(b"eXIf");
        png.extend(tiff);
        assert_eq!(block(&png).map(parse).unwrap().turn, Turn::HalfTurn);
        // A chunk of an odd length is followed by one byte that is not counted.
        let mut webp = b"RIFF\0\0\0\0WEBPVP8 \x01\0\0\0?\0EXIF".to_vec();
        webp.extend((tiff.len() as u32).to_le_bytes());
        webp.extend(tiff);
        assert_eq!(block(&webp).map(parse).unwrap().turn, Turn::HalfTurn);
    }

    #[test]
    fn a_damaged_block_says_nothing() {
        let bytes = sample("camera.jpg");
        for cut in 0..bytes.len().min(1200) {
            if let Some(block) = block(&bytes[..cut]) {
                let _ = (parse(block), thumbnail(block));
            }
        }
        assert_eq!(parse(b"MM\0*\0\0\0\x08\xff\xff"), Exif::default());
        assert_eq!(parse(b""), Exif::default());
        assert_eq!(clock("0000:00:00 00:00:00"), None);
        assert_eq!(clock("2024:06:01"), None);
        assert_eq!(clock("2024:06:01 24:00:00"), None);
    }
}
