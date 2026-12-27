//! What a JPEG says before its pictures begin.

use super::bits::next_marker;
use super::huffman::Huffman;

/// One marker with what belongs to it.
pub(super) struct Segment<'a> {
    pub(super) marker: u8,
    pub(super) body: &'a [u8],
    /// Where the next one starts.
    pub(super) end: usize,
}

/// The segment at or after `at`. `None` at the end of the picture or of the file.
pub(super) fn segment(bytes: &[u8], at: usize) -> Option<Segment<'_>> {
    let mut at = next_marker(bytes, at);
    loop {
        let marker = *bytes.get(at + 1)?;
        match marker {
            0xD9 => return None,
            // These stand alone.
            0x01 | 0xD0..=0xD8 => at = next_marker(bytes, at + 2),
            _ => {
                let length = usize::from(u16_at(bytes, at + 2)?);
                let end = at + 2 + length;
                return Some(Segment {
                    marker,
                    body: bytes.get(at + 4..end)?,
                    end,
                });
            }
        }
    }
}

pub(super) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let two = bytes.get(at..)?.first_chunk::<2>()?;
    Some(u16::from_be_bytes(*two))
}

/// One of the colours a picture is made of.
#[derive(Clone, Copy, Debug)]
pub(super) struct Component {
    pub(super) id: u8,
    /// Blocks across and down in each unit of the picture.
    pub(super) across: u32,
    pub(super) down: u32,
    pub(super) table: u8,
}

/// The picture's size and how it is coded.
#[derive(Clone, Debug)]
pub(crate) struct Frame {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(super) progressive: bool,
    pub(super) components: Vec<Component>,
}

impl Frame {
    fn read(marker: u8, body: &[u8]) -> Option<Self> {
        let &[8, high, low, wide, narrow, count, ref rest @ ..] = body else {
            return None;
        };
        let listed = rest.as_chunks::<3>().0.get(..usize::from(count))?;
        let components: Vec<Component> = listed
            .iter()
            .map(|&[id, sampling, table]| Component {
                id,
                across: u32::from(sampling >> 4),
                down: u32::from(sampling & 15),
                table: table & 3,
            })
            .collect();
        let sound =
            |part: &Component| (1..=4).contains(&part.across) && (1..=4).contains(&part.down);
        let frame = Self {
            width: u32::from(u16::from_be_bytes([wide, narrow])),
            height: u32::from(u16::from_be_bytes([high, low])),
            progressive: marker == 0xC2,
            components,
        };
        let whole = frame.width > 0
            && frame.height > 0
            && matches!(frame.components.len(), 1 | 3 | 4)
            && frame.components.iter().all(sound);
        whole.then_some(frame)
    }
}

/// What applications put into a JPEG that matters for showing it.
#[derive(Default)]
pub(crate) struct Notes<'a> {
    /// The EXIF block, as it stands in the file.
    pub(crate) exif: Option<&'a [u8]>,
    /// The parts of a colour profile, each with its number.
    profile: Vec<(u8, &'a [u8])>,
    /// Adobe's word on how the colours are written: 0 as they are, 1 YCbCr, 2 YCCK.
    pub(super) adobe: Option<u8>,
}

impl<'a> Notes<'a> {
    pub(super) fn read(&mut self, segment: &Segment<'a>) {
        let body = segment.body;
        match segment.marker {
            0xE1 if body.starts_with(b"Exif\0\0") => {
                self.exif = self.exif.or(Some(body));
            }
            0xE2 => {
                if let Some(&[part, _, ref rest @ ..]) = body.strip_prefix(b"ICC_PROFILE\0") {
                    self.profile.push((part, rest));
                }
            }
            0xEE if body.starts_with(b"Adobe") => self.adobe = body.get(11).copied(),
            _ => {}
        }
    }

    /// The colour profile, put together.
    pub(crate) fn profile(&mut self) -> Vec<u8> {
        self.profile.sort_by_key(|&(part, _)| part);
        self.profile
            .iter()
            .flat_map(|&(_, part)| part)
            .copied()
            .collect()
    }
}

/// Reads up to the picture's size, which may take some of the notes with it.
pub(crate) fn read(bytes: &[u8]) -> Option<(Frame, Notes<'_>)> {
    let mut notes = Notes::default();
    let mut at = 2;
    loop {
        let segment = segment(bytes, at)?;
        match segment.marker {
            0xC0..=0xC2 => return Some((Frame::read(segment.marker, segment.body)?, notes)),
            // The other ways of coding (lossless, arithmetic) are for scanners and archives.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCF | 0xDA => return None,
            _ => notes.read(&segment),
        }
        at = segment.end;
    }
}

/// The tables that later scans refer to.
#[derive(Default)]
pub(super) struct Tables {
    /// How much each frequency was divided by, in zigzag order.
    pub(super) steps: [Option<[u16; 64]>; 4],
    pub(super) levels: [Option<Box<Huffman>>; 4],
    pub(super) details: [Option<Box<Huffman>>; 4],
    /// Units between two restarts; none when zero.
    pub(super) restart: u32,
}

impl Tables {
    pub(super) fn read(&mut self, segment: &Segment<'_>) -> Option<()> {
        match segment.marker {
            0xDB => self.read_steps(segment.body),
            0xC4 => self.read_codes(segment.body),
            0xDD => {
                self.restart = u32::from(u16_at(segment.body, 0)?);
                Some(())
            }
            _ => Some(()),
        }
    }

    fn read_steps(&mut self, mut body: &[u8]) -> Option<()> {
        while let Some((&head, rest)) = body.split_first() {
            let mut steps = [0_u16; 64];
            if head >> 4 == 0 {
                let (listed, rest) = rest.split_first_chunk::<64>()?;
                for (step, &listed) in steps.iter_mut().zip(listed) {
                    *step = u16::from(listed);
                }
                body = rest;
            } else {
                let (listed, rest) = rest.split_first_chunk::<128>()?;
                for (step, &listed) in steps.iter_mut().zip(listed.as_chunks::<2>().0) {
                    *step = u16::from_be_bytes(listed);
                }
                body = rest;
            }
            *self.steps.get_mut(usize::from(head & 15))? = Some(steps);
        }
        Some(())
    }

    fn read_codes(&mut self, mut body: &[u8]) -> Option<()> {
        while let Some((&head, rest)) = body.split_first() {
            let (counts, rest) = rest.split_first_chunk::<16>()?;
            let count = counts.iter().map(|&count| usize::from(count)).sum();
            let (values, rest) = rest.split_at_checked(count)?;
            let table = Huffman::new(counts, values)?;
            let tables = if head >> 4 == 0 {
                &mut self.levels
            } else {
                &mut self.details
            };
            *tables.get_mut(usize::from(head & 15))? = Some(table);
            body = rest;
        }
        Some(())
    }
}

/// One pass over some of the picture.
pub(super) struct Scan {
    /// Which components, and the codes each uses for its levels and its details.
    pub(super) parts: Vec<(usize, u8, u8)>,
    /// The first and last frequency it brings.
    pub(super) first: u8,
    pub(super) last: u8,
    /// Which bit it refines, zero when it brings new values.
    pub(super) refines: u8,
    /// How many bits are still to come.
    pub(super) shift: u8,
}

impl Scan {
    pub(super) fn read(body: &[u8], frame: &Frame) -> Option<Self> {
        let (&count, rest) = body.split_first()?;
        let (listed, rest) = rest.split_at_checked(usize::from(count) * 2)?;
        let &[first, last, bits, ..] = rest else {
            return None;
        };
        let parts = listed
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[id, codes]| {
                let index = frame.components.iter().position(|part| part.id == id)?;
                Some((index, codes >> 4 & 3, codes & 3))
            })
            .collect::<Option<Vec<_>>>()?;
        let scan = Self {
            parts,
            first,
            last,
            refines: bits >> 4,
            shift: bits & 15,
        };
        let sound = (1..=4).contains(&scan.parts.len())
            && (!frame.progressive
                || (first <= last
                    && last < 64
                    && scan.shift < 14
                    && (first > 0) == (last > 0)
                    && (first == 0 || scan.parts.len() == 1)));
        sound.then_some(scan)
    }
}
