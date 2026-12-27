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
/// Where the parts of a picture are, and the fields with their lengths.
const PICTURE: [(u16, u16); 3] = [(0x0111, 0x0117), (0x0144, 0x0145), (0x0201, 0x0202)];
/// What a picture that is pressed as in a JPEG needs besides.
const TABLES: u16 = 0x015b;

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

/// What there is to do, once all lists were looked at.
#[derive(Default)]
struct Found {
    gone: Vec<Range<usize>>,
    photoshop: Vec<Range<usize>>,
    /// The lists with a place, and the fields that lead there: the list and where in it.
    places: Vec<usize>,
    leads: Vec<(usize, usize)>,
    /// The bytes of the pictures, in order. A field may say that it is longer than it is.
    picture: Vec<Range<usize>>,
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

    /// The numbers that a field has.
    fn numbers(&self, field: &Field) -> Vec<usize> {
        let value = self.value(field).unwrap_or(0..0);
        match field.kind {
            3 => value
                .step_by(2)
                .filter_map(|at| self.u16(at).map(usize::from))
                .collect(),
            _ => value
                .step_by(4)
                .filter_map(|at| self.u32(at).map(|it| it as usize))
                .collect(),
        }
    }

    /// Blanks `range`, but not what is part of a picture.
    fn blank(&mut self, range: Range<usize>, picture: &[Range<usize>]) {
        let mut from = range.start;
        let first = picture.partition_point(|part| part.end <= from);
        for part in picture.iter().skip(first) {
            if part.start >= range.end {
                break;
            }
            self.part((from < part.start).then_some(from..part.start))
                .fill(0);
            from = part.end;
        }
        self.part((from < range.end).then_some(from..range.end))
            .fill(0);
    }

    /// Takes the field at `lead` out of the list at `at`. The only one stays, as there is no list
    /// of none.
    fn take_out(&mut self, (at, lead): (usize, usize)) {
        let count = self.u16(at).unwrap_or(0);
        // What follows the list says where the next is.
        let end = at + 2 + usize::from(count) * 12 + 4;
        if count < 2 || end > self.bytes.len() || lead + 12 > end {
            return;
        }
        self.bytes.copy_within(lead + 12..end, lead);
        self.part(Some(end - 12..end)).fill(0);
        let count = count - 1;
        let count = if self.little {
            count.to_le_bytes()
        } else {
            count.to_be_bytes()
        };
        self.part(Some(at..at + 2)).copy_from_slice(&count);
    }

    /// Where the picture of the list with these `fields` is.
    fn picture(&self, fields: &[Field]) -> Vec<Range<usize>> {
        let field = |number| fields.iter().find(|field| field.number == number);
        let numbers = |number| field(number).map_or(Vec::new(), |field| self.numbers(field));
        let parts = PICTURE.iter().flat_map(|&(starts, lengths)| {
            let lengths = numbers(lengths);
            numbers(starts).into_iter().zip(lengths)
        });
        let parts = parts.map(|(start, length)| start..start.saturating_add(length));
        let tables = field(TABLES).and_then(|field| self.value(field));
        parts
            .chain(tables)
            .filter(|part| !part.is_empty())
            .collect()
    }

    fn look(&self) -> Found {
        let mut found = Found::default();
        let mut waiting: VecDeque<usize> = self.u32(4).map(|at| at as usize).into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(at) = waiting.pop_front() {
            // Lists may lead to each other in a circle.
            if at == 0 || seen.len() >= MOST_LISTS || !seen.insert(at) {
                continue;
            }
            let (fields, end) = self.list(at);
            waiting.extend(self.u32(end).map(|next| next as usize));
            found.picture.extend(self.picture(&fields));
            for field in &fields {
                match field.number {
                    PHOTOSHOP => found.photoshop.extend(self.value(field)),
                    PLACE => {
                        found
                            .places
                            .extend(self.u32(field.at).map(|at| at as usize));
                        found.leads.push((at, field.at - 8));
                    }
                    number if GONE.contains(&number) => found.gone.extend(self.value(field)),
                    number if LISTS.contains(&number) => {
                        waiting.extend(self.numbers(field).into_iter().take(MOST_LISTS));
                    }
                    _ => {}
                }
            }
        }
        found.picture = in_order(found.picture);
        found
    }

    fn clean(&mut self) {
        let found = self.look();
        for range in found.gone {
            self.blank(range, &found.picture);
        }
        for range in found.photoshop {
            photoshop(self.part(Some(range)));
        }
        // The values of the place, then the list itself.
        for at in found.places {
            let (fields, end) = self.list(at);
            let values: Vec<_> = fields.iter().filter_map(|it| self.value(it)).collect();
            let list = at..end.min(self.bytes.len());
            for range in values.into_iter().chain([list]) {
                self.blank(range, &found.picture);
            }
        }
        // The last of a list first, as those after it move.
        for lead in found.leads.into_iter().rev() {
            self.take_out(lead);
        }
    }
}

/// The same bytes as `parts`, in order and none twice.
fn in_order(mut parts: Vec<Range<usize>>) -> Vec<Range<usize>> {
    parts.sort_unstable_by_key(|part| part.start);
    let mut all: Vec<Range<usize>> = Vec::new();
    for part in parts {
        match all.last_mut() {
            Some(last) if part.start <= last.end => last.end = last.end.max(part.end),
            _ => all.push(part),
        }
    }
    all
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
