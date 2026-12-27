//! Icon files: several sizes of one picture, of which the largest is taken.

use rune_codecs::DecodeLimits;

use super::header::At;
use super::{Raw, bmp, png};

/// The largest picture in the file, as its size and bytes.
fn largest(bytes: &[u8]) -> Option<([u32; 2], &[u8])> {
    let count = bytes.le16(4)? as usize;
    let entries = bytes.get(6..)?.as_chunks::<16>().0.iter().take(count);
    // A side of 256 does not fit its byte and is written as zero.
    let side = |byte: Option<&u8>| match byte.copied() {
        None | Some(0) => 256,
        Some(side) => u32::from(side),
    };
    let entry = entries
        .rev()
        .max_by_key(|entry| (side(entry.first()), entry.le16(6)))?;
    let (length, start) = (entry.le32(8)? as usize, entry.le32(12)? as usize);
    let size = [side(entry.first()), side(entry.get(1))];
    let picture = bytes.get(start..).unwrap_or_default();
    Some((size, picture.get(..length).unwrap_or(picture)))
}

/// The size of the largest picture.
pub(super) fn size(bytes: &[u8]) -> Option<[u32; 2]> {
    largest(bytes).map(|(size, _)| size)
}

/// Reads the largest picture so that it fits a square of `most`.
pub(super) fn decode(bytes: &[u8], most: u32, limits: DecodeLimits) -> Option<Raw> {
    let (_, picture) = largest(bytes)?;
    if picture.starts_with(b"\x89PNG") {
        png::decode(picture, most, limits)
    } else {
        bmp::decode_icon(picture, most)
    }
}
