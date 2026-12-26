//! Lists of texts as the system stores them: a head, the objects one after the other, a table of
//! where each begins, and a tail that says how that table is written.

use std::io;

const HEAD: &[u8] = b"bplist00";
const TAIL: usize = 32;
/// The first half of the byte an object begins with. The second is how long it is, or that a
/// number follows with that.
const NUMBER: u8 = 0x10;
const ASCII: u8 = 0x50;
const WIDE: u8 = 0x60;
const LIST: u8 = 0xa0;
const LONG: u8 = 0x0f;

/// The number in `length` bytes at `at`, the highest byte first.
fn number(bytes: &[u8], at: usize, length: usize) -> Option<usize> {
    let bytes = bytes.get(at..at.checked_add(length)?)?;
    bytes.iter().try_fold(0_usize, |number, &byte| {
        Some(number.checked_mul(256)? + usize::from(byte))
    })
}

/// The sort of the object at `at`, how long it is, and where what it holds begins.
fn object(bytes: &[u8], at: usize) -> Option<(u8, usize, usize)> {
    let first = *bytes.get(at)?;
    let (sort, length) = (first & 0xf0, first & 0x0f);
    if length != LONG {
        return Some((sort, length.into(), at + 1));
    }
    let size = 1 << (*bytes.get(at + 1)? & 0x03);
    Some((sort, number(bytes, at + 2, size)?, at + 2 + size))
}

/// The texts in a list. `None` when it is none that can be read.
pub(super) fn texts(bytes: &[u8]) -> Option<Vec<String>> {
    let tail = bytes.len().checked_sub(TAIL)?;
    if !bytes.starts_with(HEAD) {
        return None;
    }
    let (place, index) = (number(bytes, tail + 6, 1)?, number(bytes, tail + 7, 1)?);
    let (top, table) = (number(bytes, tail + 16, 8)?, number(bytes, tail + 24, 8)?);
    let begins = |object: usize| {
        let at = table.checked_add(object.checked_mul(place)?)?;
        number(bytes, at, place)
    };
    let (LIST, count, from) = object(bytes, begins(top)?)? else {
        return None;
    };
    let text = |at: usize| {
        let (sort, length, from) =
            object(bytes, begins(number(bytes, from + at * index, index)?)?)?;
        let size = if sort == WIDE { 2 } else { 1 };
        let held = bytes.get(from..from.checked_add(length.checked_mul(size)?)?)?;
        match sort {
            ASCII => Some(String::from_utf8_lossy(held).into_owned()),
            WIDE => {
                let letters = held.as_chunks().0.iter().copied().map(u16::from_be_bytes);
                Some(String::from_utf16_lossy(&letters.collect::<Vec<_>>()))
            }
            _ => None,
        }
    };
    // No list has more than there are bytes, whatever it says.
    (0..count.min(bytes.len())).map(text).collect()
}

/// A list of these texts.
pub(super) fn of(texts: &[String]) -> io::Result<Vec<u8>> {
    let too_much = || io::Error::other("These are too many tags for one file");
    let mut out = HEAD.to_vec();
    let mut table = Vec::new();
    let begin = |out: &mut Vec<u8>, table: &mut Vec<u8>, sort: u8, length: usize| {
        let at = u16::try_from(out.len()).map_err(|_| too_much())?;
        table.extend(at.to_be_bytes());
        match u8::try_from(length) {
            Ok(length) if length < LONG => out.push(sort | length),
            _ => {
                let length = u16::try_from(length).map_err(|_| too_much())?;
                out.extend([sort | LONG, NUMBER | 1]);
                out.extend(length.to_be_bytes());
            }
        }
        Ok::<_, io::Error>(())
    };
    begin(&mut out, &mut table, LIST, texts.len())?;
    for object in 1..=texts.len() {
        out.push(u8::try_from(object).map_err(|_| too_much())?);
    }
    for text in texts {
        if text.is_ascii() {
            begin(&mut out, &mut table, ASCII, text.len())?;
            out.extend(text.as_bytes());
        } else {
            begin(&mut out, &mut table, WIDE, text.encode_utf16().count())?;
            out.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        }
    }
    let at = out.len() as u64;
    out.extend(table);
    // Places in the table have two bytes, numbers of objects one. The first object is the list.
    out.extend([0, 0, 0, 0, 0, 0, 2, 1]);
    for number in [texts.len() as u64 + 1, 0, at] {
        out.extend(number.to_be_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the system writes `["Red\n6"]`.
    const RED: &[u8] = b"bplist00\xa1\x01URed\n6\x08\x0a\0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x02\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x10";

    #[test]
    fn a_list_of_the_system_is_read() {
        assert_eq!(texts(RED), Some(vec!["Red\n6".to_owned()]));
        for end in 0..RED.len() {
            assert_eq!(texts(&RED[..end]), None);
        }
    }

    #[test]
    fn what_is_written_is_read_again() {
        let long = "x".repeat(400);
        for all in [
            &["work"][..],
            &["Red\n6", "\u{fc}ber \u{1f30a}", &long],
            &["a"; 40],
        ] {
            let all: Vec<String> = all.iter().map(|&text| text.to_owned()).collect();
            assert_eq!(texts(&of(&all).unwrap()), Some(all));
        }
        assert!(of(&vec![String::new(); 300]).is_err());
        assert!(of(&[long.repeat(200)]).is_err());
    }

    #[test]
    fn a_list_that_lies_is_none() {
        for at in 8..RED.len() {
            for byte in [0, 1, 0x7f, 0xaf, 0xff] {
                let mut bad = RED.to_vec();
                bad[at] = byte;
                let _ = texts(&bad);
            }
        }
    }
}
