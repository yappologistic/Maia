//! What kind of picture a file is and how large, from its first bytes.

use super::ico;
use super::jpeg;

/// The kinds of picture read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
    Ico,
    Pnm,
}

/// The kind of picture `bytes` start with.
pub(crate) fn format(bytes: &[u8]) -> Option<Format> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Format::Png,
        [0xFF, 0xD8, ..] => Format::Jpeg,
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
        ] => Format::Webp,
        [b'G', b'I', b'F', b'8', ..] => Format::Gif,
        [b'B', b'M', ..] => Format::Bmp,
        [0, 0, 1, 0, ..] => Format::Ico,
        [b'P', b'5'..=b'7', ..] => Format::Pnm,
        _ => return None,
    })
}

/// Little and big numbers at a place in a file, `None` past its end.
pub(crate) trait At {
    fn le16(&self, at: usize) -> Option<u32>;
    fn le32(&self, at: usize) -> Option<u32>;
    fn be32(&self, at: usize) -> Option<u32>;
}

impl At for [u8] {
    #[inline]
    fn le16(&self, at: usize) -> Option<u32> {
        let two = self.get(at..)?.first_chunk()?;
        Some(u32::from(u16::from_le_bytes(*two)))
    }

    #[inline]
    fn le32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(*self.get(at..)?.first_chunk()?))
    }

    #[inline]
    fn be32(&self, at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(*self.get(at..)?.first_chunk()?))
    }
}

/// Width and height as they are stored, from the start of a file. `None` when it is no picture
/// known here, or says its size further on.
pub fn size(bytes: &[u8]) -> Option<[u32; 2]> {
    let size = match format(bytes)? {
        Format::Png if bytes.get(12..16) == Some(b"IHDR") => [bytes.be32(16)?, bytes.be32(20)?],
        Format::Png => return None,
        Format::Jpeg => {
            let (frame, _) = jpeg::read(bytes)?;
            [frame.width, frame.height]
        }
        Format::Webp => webp(bytes)?,
        Format::Gif => [bytes.le16(6)?, bytes.le16(8)?],
        // Of an old kind with small numbers, or with a height below zero for rows from the top.
        Format::Bmp if bytes.le32(14)? == 12 => [bytes.le16(18)?, bytes.le16(20)?],
        Format::Bmp => [
            bytes.le32(18)?,
            bytes.le32(22)?.cast_signed().unsigned_abs(),
        ],
        Format::Ico => ico::size(bytes)?,
        Format::Pnm => super::pnm::size(bytes)?,
    };
    (!size.contains(&0)).then_some(size)
}

fn webp(bytes: &[u8]) -> Option<[u32; 2]> {
    let le24 = |at: usize| Some(bytes.le16(at)? | u32::from(*bytes.get(at + 2)?) << 16);
    Some(match bytes.get(12..16)? {
        b"VP8 " => [bytes.le16(26)? & 0x3FFF, bytes.le16(28)? & 0x3FFF],
        b"VP8L" => {
            let bits = bytes.le32(21)?;
            [1 + (bits & 0x3FFF), 1 + (bits >> 14 & 0x3FFF)]
        }
        b"VP8X" => [1 + le24(24)?, 1 + le24(27)?],
        _ => return None,
    })
}
