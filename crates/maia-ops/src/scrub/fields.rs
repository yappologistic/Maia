//! The fields of a TIFF, which is also what Exif is written in: lists of numbered fields, some
//! of which lead to further lists. Any number in it may be wrong or meant to do harm.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;

use super::formats::photoshop;

/// The lists looked at. A photo has five or so; a TIFF has one for each page.
const MOST_LISTS: usize = 4096;
/// The fields looked at in one list; real ones have some fifty.
const MOST_FIELDS: usize = 4096;

/// Fields that say who or what made the picture.
const GONE: [u16; 17] = [
    0x010f, // make of the camera
    0x0110, // its model
    0x0131, // its program, which on a phone names the model
    0x013b, // artist
    0x013c, // the computer or phone
    0x9c9d, // author, as Windows writes it
    0x927c, // the maker's own notes, which can hold any of these
    0xa430, // owner
    0xa431, // serial number
    0xa433, // make of the lens
    0xa434, // its model
    0xa435, // its serial number
    0xc614, 0xc615, // model, again, twice
    0xc62f, // serial number, again
    0x02bc, // an XMP record
    0x83bb, // an IPTC record, which can name the city
];
/// Photoshop's records, which can hold the IPTC one once more.
const PHOTOSHOP: u16 = 0x8649;
/// Fields that lead to more lists: smaller versions, and the Exif in a TIFF.
const LISTS: [u16; 2] = [0x014a, 0x8769];
/// The field that leads to the list with the place.
const PLACE: u16 = 0x8825;

struct Field {
    number: u16,
    kind: u16,
    count: u32,
    /// Where the value is, or where it says where that is.
    at: usize,
}

struct Tiff<'a> {
    bytes: &'a mut [u8],
    little: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    /// The fields of the list at `at`, and where the list ends.
    fn list(&self, at: usize) -> (Vec<Field>, usize) {
        let count = usize::from(self.u16(at).unwrap_or(0));
        let field = |index: usize| {
            let at = at + 2 + index * 12;
            Some(Field {
                number: self.u16(at)?,
                kind: self.u16(at + 2)?,
                count: self.u32(at + 4)?,
                at: self.u32(at + 8).map(|_| at + 8)?,
            })
        };
        let fields = (0..count.min(MOST_FIELDS)).map_while(field).collect();
        (fields, at + 2 + count * 12)
    }

    /// Where a field's value is; no more of it than the file has.
    fn value(&self, field: &Field) -> Option<Range<usize>> {
        let unit = match field.kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let size = (field.count as usize).saturating_mul(unit);
        let from = if size <= 4 {
            field.at
        } else {
            self.u32(field.at)? as usize
        };
        let end = from.saturating_add(size).min(self.bytes.len());
        (from < end).then_some(from..end)
    }

    fn part(&mut self, range: Option<Range<usize>>) -> &mut [u8] {
        let part = range.and_then(|range| self.bytes.get_mut(range));
        part.unwrap_or_default()
    }

    fn blank(&mut self, field: &Field) {
        let value = self.value(field);
        self.part(value).fill(0);
    }

    /// Empties the list with the place: its values, then the list itself.
    fn empty(&mut self, at: usize) {
        let (fields, end) = self.list(at);
        for field in &fields {
            self.blank(field);
        }
        let end = end.min(self.bytes.len());
        self.part((at < end).then_some(at..end)).fill(0);
    }

    fn clean(&mut self) {
        let mut waiting: VecDeque<usize> = self.u32(4).map(|at| at as usize).into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(at) = waiting.pop_front() {
            // Lists may lead to each other in a circle.
            if at == 0 || seen.len() >= MOST_LISTS || !seen.insert(at) {
                continue;
            }
            let (fields, end) = self.list(at);
            waiting.extend(self.u32(end).map(|next| next as usize));
            for field in &fields {
                if GONE.contains(&field.number) {
                    self.blank(field);
                } else if field.number == PHOTOSHOP {
                    let value = self.value(field);
                    photoshop(self.part(value));
                } else if field.number == PLACE {
                    if let Some(place) = self.u32(field.at) {
                        self.empty(place as usize);
                    }
                } else if LISTS.contains(&field.number) {
                    let value = self.value(field).unwrap_or(0..0);
                    let lists = value.step_by(4).take(MOST_LISTS);
                    let lists = lists.filter_map(|at| self.u32(at)).map(|at| at as usize);
                    waiting.extend(lists.collect::<Vec<_>>());
                }
            }
        }
    }
}

/// Blanks what tells place and camera in a TIFF, or in Exif without its heading. Whether it is
/// one.
pub(super) fn clean(bytes: &mut [u8]) -> bool {
    let little = match bytes.first_chunk() {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return false,
    };
    Tiff { bytes, little }.clean();
    true
}
