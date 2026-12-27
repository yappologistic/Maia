//! Where JPEG, PNG and WebP keep what tells place and camera.

use super::fields;

const EXIF: &[u8] = b"Exif\0\0";
/// The headings of XMP records in a JPEG.
const XMP: [&[u8]; 2] = [
    b"http://ns.adobe.com/xap/1.0/\0",
    b"http://ns.adobe.com/xmp/extension/\0",
];

/// Cleans a picture in memory; it keeps its length. Whether it is of a kind known here.
pub(super) fn clean(bytes: &mut [u8]) -> bool {
    if bytes.starts_with(b"\xff\xd8\xff") {
        let end = jpeg(bytes, false).unwrap_or(bytes.len());
        after_jpeg(bytes.get_mut(end..).unwrap_or_default());
        true
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes);
        true
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        webp(bytes);
        true
    } else {
        fields::clean(bytes)
    }
}

/// Exif with its heading or without.
fn exif(bytes: &mut [u8]) {
    let from = if bytes.starts_with(EXIF) {
        EXIF.len()
    } else {
        0
    };
    let fields = bytes.get_mut(from..).unwrap_or_default();
    if !fields::clean(fields) {
        // Not to be read here, but perhaps by others.
        fields.fill(0);
    }
}

/// Cleans the JPEG that `bytes` begin with, and says where it ends. A `strict` one is only one
/// when all its parts follow each other without a gap.
fn jpeg(bytes: &mut [u8], strict: bool) -> Option<usize> {
    let mut at = 2;
    loop {
        let rest = bytes.get(at..)?;
        if !rest.starts_with(b"\xff") {
            if strict {
                return None;
            }
            at += memchr::memchr(0xff, rest)?;
            continue;
        }
        let marker = *rest.get(1)?;
        match marker {
            // One that only fills, and those without a length.
            0xff => at += 1,
            0x00 | 0x01 | 0xd0..=0xd8 => at += 2,
            0xd9 => return Some(at + 2),
            _ => {
                let length = usize::from(u16::from_be_bytes(*rest.get(2..)?.first_chunk()?));
                let end = (at + 2 + length.max(2)).min(bytes.len());
                segment(marker, bytes.get_mut(at + 4..end).unwrap_or_default());
                at = end;
                if marker == 0xda {
                    at += picture(bytes.get(at..)?);
                }
            }
        }
    }
}

/// How long the compressed picture is that `bytes` begin with: up to the next marker.
fn picture(bytes: &[u8]) -> usize {
    for at in memchr::memchr_iter(0xff, bytes) {
        if !matches!(bytes.get(at + 1), Some(0x00 | 0xff | 0xd0..=0xd7)) {
            return at;
        }
    }
    bytes.len()
}

fn segment(marker: u8, segment: &mut [u8]) {
    match marker {
        0xe1 => {
            if segment.starts_with(EXIF) {
                exif(segment);
            }
            for heading in XMP {
                if segment.starts_with(heading) {
                    // Such a record may end in any number of spaces.
                    let text = segment.get_mut(heading.len()..);
                    text.unwrap_or_default().fill(b' ');
                }
            }
        }
        0xed => {
            const HEADING: &[u8] = b"Photoshop 3.0\0";
            if segment.starts_with(HEADING) {
                photoshop(segment.get_mut(HEADING.len()..).unwrap_or_default());
            }
        }
        // Signed statements of where a picture comes from: the signature is void anyway once
        // the rest of it is gone.
        0xeb if segment.get(12..16) == Some(b"jumb") => segment.fill(0),
        _ => {}
    }
}

/// What hangs on after a JPEG. Pictures there, such as a smaller version or the one for bright
/// screens, are cleaned like the first. Anything else is blanked: the video of a moving photo
/// says once more where it was taken.
fn after_jpeg(mut rest: &mut [u8]) {
    while let Some(at) = memchr::memmem::find(rest, b"\xff\xd8\xff") {
        let (before, from) = rest.split_at_mut(at);
        before.fill(0);
        let end = jpeg(from, true).unwrap_or_else(|| {
            from.get_mut(..3).unwrap_or_default().fill(0);
            3
        });
        rest = from.get_mut(end..).unwrap_or_default();
    }
    rest.fill(0);
}

/// Photoshop's records: the IPTC one among them is blanked.
pub(super) fn photoshop(records: &mut [u8]) {
    let mut at = 0;
    while records.get(at..at + 4) == Some(b"8BIM") {
        let number = records.get(at + 4..at + 6).map(<[u8]>::to_vec);
        // A name with its length before it, filled up to an even one.
        let name = records.get(at + 6).copied().map_or(0, usize::from);
        let size_at = at + 6 + (name + 1).next_multiple_of(2);
        let size = records.get(size_at..).and_then(<[u8]>::first_chunk);
        let Some(size) = size.map(|&size| u32::from_be_bytes(size) as usize) else {
            return;
        };
        let from = size_at + 4;
        let end = from.saturating_add(size).min(records.len());
        if number.as_deref() == Some(b"\x04\x04") {
            records.get_mut(from..end).unwrap_or_default().fill(0);
        }
        at = end + (size & 1);
    }
}

fn png(bytes: &mut [u8]) {
    let mut at = 8;
    loop {
        let Some(rest) = bytes.get_mut(at..) else {
            return;
        };
        let length = rest
            .first_chunk()
            .map(|&length| u32::from_be_bytes(length) as usize);
        let end = length.and_then(|length| length.checked_add(8));
        let (Some(end), Some(kind)) = (end, rest.get(4..8)) else {
            return;
        };
        let last = kind == b"IEND";
        let drawn = kind == b"IDAT";
        let Some(chunk) = rest.get_mut(4..end.saturating_add(4)) else {
            // Cut off: of anything but the picture nothing is kept.
            if !drawn {
                rest.get_mut(8..).unwrap_or_default().fill(0);
            }
            return;
        };
        png_chunk(chunk);
        at += end + 4;
        if last {
            bytes.get_mut(at..).unwrap_or_default().fill(0);
            return;
        }
    }
}

/// Cleans a chunk, given as its kind, what is in it and its checksum.
fn png_chunk(chunk: &mut [u8]) {
    let Some((all, checksum)) = chunk.split_last_chunk_mut::<4>() else {
        return;
    };
    let Some((kind, inside)) = all.split_first_chunk_mut::<4>() else {
        return;
    };
    match &*kind {
        b"eXIf" => exif(inside),
        b"tEXt" | b"zTXt" | b"iTXt" if !says_too_much(inside) => return,
        b"tEXt" | b"zTXt" | b"iTXt" | b"caBX" => {
            // An empty comment of the same length instead.
            *kind = *b"tEXt";
            inside.fill(b' ');
            let name: &[u8] = if inside.len() > 7 {
                b"Comment\0"
            } else {
                b"C\0"
            };
            if let Some(start) = inside.get_mut(..name.len()) {
                start.copy_from_slice(name);
            }
        }
        _ => return,
    }
    *checksum = crc(all).to_be_bytes();
}

/// Whether a text in a PNG is a copy of the Exif, XMP or IPTC, or a field out of them that tells
/// place or camera ("exif:GPSLatitude", "tiff:Make").
fn says_too_much(text: &[u8]) -> bool {
    let name = text.split(|&byte| byte == 0).next().unwrap_or_default();
    let name = name.to_ascii_lowercase();
    if name.starts_with(b"xml:com.adobe.xmp") {
        return true;
    }
    if let Some(record) = name.strip_prefix(b"raw profile type ") {
        return matches!(record, b"exif" | b"xmp" | b"app1" | b"iptc" | b"8bim");
    }
    let field = name.strip_prefix(b"exif:").or(name.strip_prefix(b"tiff:"));
    let words: [&[u8]; 9] = [
        b"gps",
        b"make",
        b"model",
        b"serial",
        b"owner",
        b"artist",
        b"lens",
        b"computer",
        b"software",
    ];
    field.is_some_and(|field| {
        let has = |word: &&[u8]| memchr::memmem::find(field, word).is_some();
        words.iter().any(has)
    })
}

/// The checksum a PNG chunk ends with.
fn crc(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let odd = crc & 1 != 0;
            crc >>= 1;
            if odd {
                crc ^= 0xedb8_8320;
            }
        }
    }
    !crc
}

fn webp(bytes: &mut [u8]) {
    let mut at = 12;
    while let Some(rest) = bytes.get_mut(at..)
        && let Some((head, inside)) = rest.split_first_chunk_mut::<8>()
    {
        let [kind @ .., a, b, c, d] = *head;
        let length = u32::from_le_bytes([a, b, c, d]) as usize;
        let end = length.min(inside.len());
        let chunk = inside.get_mut(..end).unwrap_or_default();
        match &kind {
            b"EXIF" => exif(chunk),
            b"XMP " => chunk.fill(b' '),
            b"C2PA" => chunk.fill(0),
            _ => {}
        }
        at += 8 + end + (length & 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checksum_is_the_one_of_png() {
        assert_eq!(crc(b"IEND"), 0xae42_6082);
    }
}
