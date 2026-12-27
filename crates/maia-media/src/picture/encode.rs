//! Writing PNG, and the words that stand beside its pixels.

use fdeflate::Compressor;
use rune_deflate::crc32;

use super::header::At;
use crate::pixels::{PIXEL, Pixels};

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// `pixels` as a PNG with `words` in it, each a name and what it says. Quick to make rather
/// than as small as can be.
pub fn encode_png(pixels: &Pixels, words: &[(&str, &str)]) -> Option<Vec<u8>> {
    let mut out = SIGNATURE.to_vec();
    let [width, height] = pixels.size().map(u32::to_be_bytes);
    // Eight bits, red, green, blue and alpha, not interlaced.
    chunk(&mut out, *b"IHDR", &[&width, &height, &[8, 6, 0, 0, 0]]);
    for (name, says) in words {
        chunk(
            &mut out,
            *b"tEXt",
            &[name.as_bytes(), b"\0", says.as_bytes()],
        );
    }
    chunk(&mut out, *b"IDAT", &[&packed(pixels)?]);
    chunk(&mut out, *b"IEND", &[]);
    Some(out)
}

/// The rows, each as what is different from the one above it. Neighbours are much alike, and
/// `fdeflate` is made for the many small numbers that this gives.
fn packed(pixels: &Pixels) -> Option<Vec<u8>> {
    const UP: u8 = 2;
    let mut packer = Compressor::new(vec![]).ok()?;
    let stride = pixels.width() as usize * PIXEL;
    let clear = vec![0; stride];
    let (mut above, mut line) = (&clear[..], Vec::with_capacity(stride + 1));
    for row in pixels.rows() {
        line.clear();
        line.push(UP);
        line.extend(row.iter().zip(above).map(|(a, b)| a.wrapping_sub(*b)));
        packer.write_data(&line).ok()?;
        above = row;
    }
    packer.finish().ok()
}

/// Adds a chunk: how long it is, its kind, what it holds, and a sum to check them by.
fn chunk(out: &mut Vec<u8>, kind: [u8; 4], parts: &[&[u8]]) {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    out.extend((length as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    for part in parts {
        out.extend_from_slice(part);
    }
    let sum = crc32(out.get(start..).unwrap_or_default());
    out.extend(sum.to_be_bytes());
}

/// The words in a PNG, by their names.
pub(crate) fn words(png: &[u8]) -> Vec<(String, String)> {
    // Other programs write about ten.
    const MOST: usize = 100;
    let mut words = vec![];
    let mut rest = png.strip_prefix(SIGNATURE).unwrap_or_default();
    while let Some(length) = rest.be32(0)
        && words.len() < MOST
    {
        let Some(chunk) = rest.get(4..8 + length as usize) else {
            break;
        };
        if let Some(body) = chunk.strip_prefix(b"tEXt")
            && let Some(end) = memchr::memchr(0, body)
        {
            // Latin-1: each byte is a character.
            let text = |bytes: &[u8]| bytes.iter().map(|&byte| byte as char).collect::<String>();
            let (name, says) = body.split_at(end);
            words.push((text(name), text(says.get(1..).unwrap_or_default())));
        }
        rest = rest.get(12 + length as usize..).unwrap_or_default();
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::decode;

    #[test]
    fn what_is_written_reads_back_with_its_words() {
        let mut seed = 7_u32;
        let rgba: Vec<u8> = (0..200_u32 * 90)
            .flat_map(|index| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let (x, y) = (index % 200, index / 200);
                [
                    (x / 2) as u8,
                    (y + (seed >> 29)) as u8,
                    ((x + y) / 3) as u8,
                    255,
                ]
            })
            .collect();
        let pixels = Pixels::new(200, 90, rgba).unwrap();
        let given = [("Thumb::URI", "file:///x/a%20b.jpg"), ("Software", "Maia")];
        let png = encode_png(&pixels, &given).unwrap();
        assert_eq!(decode(&png, 200).unwrap().pixels, pixels);
        let read = words(&png);
        let read: Vec<(&str, &str)> = read.iter().map(|(a, b)| (&**a, &**b)).collect();
        assert_eq!(read, given);
        assert!(png.len() < pixels.bytes() / 2, "{} bytes", png.len());
        for cut in 0..png.len().min(300) {
            let _ = words(&png[..cut]);
        }
    }
}
