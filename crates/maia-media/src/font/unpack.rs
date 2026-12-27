//! Web fonts (WOFF) back as the fonts they were made from.

use std::borrow::Cow;

use rune_deflate::decompress_zlib_limit;

use super::{LARGEST, Plain};
use crate::picture::header::At;

/// The font as its tables are read: TrueType and OpenType as they are, a collection too, and a
/// WOFF with its tables unpacked.
pub(super) fn plain(bytes: &[u8]) -> Result<Plain<'_>, String> {
    match bytes.get(..4) {
        Some(b"wOF2") => Err("WOFF2 fonts can't be shown here".to_owned()),
        Some(b"wOFF") => unpacked(bytes)
            .map(Cow::Owned)
            .ok_or_else(|| "This WOFF font is damaged".to_owned()),
        Some(b"\0\x01\0\0" | b"OTTO" | b"true" | b"ttcf") => Ok(Cow::Borrowed(bytes)),
        _ => Err("Not a font".to_owned()),
    }
}

struct Table<'a> {
    tag: u32,
    sum: u32,
    data: Cow<'a, [u8]>,
}

/// Each table is unpacked, or taken as it is, and a new directory is written before them.
fn unpacked(bytes: &[u8]) -> Option<Vec<u8>> {
    let kind = bytes.be32(4)?;
    let count = (bytes.be32(12)? >> 16) as u16;
    if count == 0 || count > 512 {
        return None;
    }
    let mut left = LARGEST as usize;
    let mut tables = vec![];
    for index in 0..usize::from(count) {
        let entry = 44 + index * 20;
        let number = |at: usize| bytes.be32(entry + at).map(|number| number as usize);
        let (start, packed, length) = (number(4)?, number(8)?, number(12)?);
        // They may say anything about their lengths. Together they get what one font may take.
        left = left.checked_sub(length)?;
        let data = bytes.get(start..start.checked_add(packed)?)?;
        let data = if packed < length {
            Cow::Owned(decompress_zlib_limit(data, length).ok()?)
        } else {
            Cow::Borrowed(data)
        };
        if data.len() != length {
            return None;
        }
        tables.push(Table {
            tag: bytes.be32(entry)?,
            sum: bytes.be32(entry + 16)?,
            data,
        });
    }
    // They are looked up by halving, so they have to be in order.
    tables.sort_by_key(|table| table.tag);
    let power: u16 = 1 << count.ilog2();
    let directory = 12 + usize::from(count) * 16;
    let total: usize = tables.iter().map(|table| table.data.len() + 3).sum();
    let mut out = Vec::with_capacity(directory + total);
    out.extend(kind.to_be_bytes());
    for number in [
        count,
        power * 16,
        power.ilog2() as u16,
        (count - power) * 16,
    ] {
        out.extend(number.to_be_bytes());
    }
    let mut start = directory;
    for table in &tables {
        for number in [table.tag, table.sum, start as u32, table.data.len() as u32] {
            out.extend(number.to_be_bytes());
        }
        start += table.data.len().next_multiple_of(4);
    }
    for table in &tables {
        out.extend_from_slice(&table.data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}
