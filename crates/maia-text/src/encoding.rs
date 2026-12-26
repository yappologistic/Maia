//! How a file writes its characters: found out when it is read, and kept when it is saved.

use std::borrow::Cow;
use std::fmt;

/// How much of a file is looked at to tell text from other data.
const LOOK: usize = 8 << 10;

/// The encodings that text is read and written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// What nearly every file is in.
    #[default]
    Utf8,
    /// Two bytes for each character, the low one first, as Windows writes it.
    Utf16Little,
    /// Two bytes for each character, the high one first.
    Utf16Big,
    /// One byte for each character of western Europe (Windows-1252, which has all of Latin-1).
    Western,
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Little => "UTF-16 LE",
            Self::Utf16Big => "UTF-16 BE",
            Self::Western => "Windows-1252",
        })
    }
}

/// How a file is encoded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// Its encoding.
    pub encoding: Encoding,
    /// It begins with the mark that says so (a "BOM").
    pub has_mark: bool,
}

/// The characters Windows-1252 has where Latin-1 has control characters.
const WESTERN: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

impl Written {
    /// How a file that begins with these bytes is encoded. `None` when it is not text.
    pub fn of(start: &[u8]) -> Option<Self> {
        let marked = |encoding| Self {
            encoding,
            has_mark: true,
        };
        let guessed = |encoding| Self {
            encoding,
            has_mark: false,
        };
        match start {
            [0xef, 0xbb, 0xbf, ..] => return Some(marked(Encoding::Utf8)),
            // UTF-32 begins like this too, and nobody writes it.
            [0xff, 0xfe, 0, 0, ..] => return None,
            [0xff, 0xfe, ..] => return Some(marked(Encoding::Utf16Little)),
            [0xfe, 0xff, ..] => return Some(marked(Encoding::Utf16Big)),
            _ => {}
        }
        let look = start.get(..LOOK).unwrap_or(start);
        if look.contains(&0) {
            return utf16_without_mark(look).map(guessed);
        }
        let (mut wrong, mut right) = (0, 0);
        for chunk in look.utf8_chunks() {
            wrong += usize::from(!chunk.invalid().is_empty());
            right += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        }
        // Where the look ends it may cut a character.
        let cuts = std::str::from_utf8(look).is_err_and(|error| error.error_len().is_none());
        wrong -= usize::from(cuts);
        if wrong == 0 {
            return Some(guessed(Encoding::Utf8));
        }
        let controls = look.iter().filter(|&&byte| byte < 9).count();
        if controls > 4 || controls * 20 > look.len() {
            return None;
        }
        // In a text of one byte for each character hardly any two of them happen to be right as
        // UTF-8. Where most are, it is UTF-8 with some damage.
        Some(guessed(if wrong > right {
            Encoding::Western
        } else {
            Encoding::Utf8
        }))
    }

    /// Bytes of the mark at the start.
    pub fn mark(self) -> &'static [u8] {
        match (self.has_mark, self.encoding) {
            (false, _) | (_, Encoding::Western) => &[],
            (true, Encoding::Utf8) => &[0xef, 0xbb, 0xbf],
            (true, Encoding::Utf16Little) => &[0xff, 0xfe],
            (true, Encoding::Utf16Big) => &[0xfe, 0xff],
        }
    }

    /// A whole file as text, without its mark. `None` when some of it cannot be read, so that
    /// writing the text back would change it.
    pub fn read(self, file: &[u8]) -> Option<Cow<'_, str>> {
        let bytes = file.strip_prefix(self.mark())?;
        match self.encoding {
            Encoding::Utf8 => std::str::from_utf8(bytes).ok().map(Cow::Borrowed),
            Encoding::Western => Some(self.encoding.read(bytes)),
            Encoding::Utf16Little | Encoding::Utf16Big => {
                let text = self.encoding.read(bytes);
                (self.write(&text).ok()? == file).then_some(text)
            }
        }
    }

    /// `text` as it stands in the file, its mark first. The error is the first character that
    /// the encoding does not have.
    pub fn write(self, text: &str) -> Result<Vec<u8>, char> {
        let mut out = Vec::with_capacity(text.len() + 3);
        out.extend_from_slice(self.mark());
        match self.encoding {
            Encoding::Utf8 => out.extend_from_slice(text.as_bytes()),
            Encoding::Utf16Little => out.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
            Encoding::Utf16Big => out.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
            Encoding::Western => {
                for character in text.chars() {
                    out.push(western(character).ok_or(character)?);
                }
            }
        }
        Ok(out)
    }
}

impl Encoding {
    /// Some bytes of a file as text. What cannot be read becomes `�`.
    pub fn read(self, bytes: &[u8]) -> Cow<'_, str> {
        let wide = |unit: fn([u8; 2]) -> u16| {
            let (units, _) = bytes.as_chunks::<2>();
            let units = units.iter().map(|&pair| unit(pair));
            char::decode_utf16(units)
                .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect::<String>()
                .into()
        };
        match self {
            Self::Utf8 => String::from_utf8_lossy(bytes),
            Self::Western => bytes.iter().map(|&byte| from_western(byte)).collect(),
            Self::Utf16Little => wide(u16::from_le_bytes),
            Self::Utf16Big => wide(u16::from_be_bytes),
        }
    }

    /// Where a line ends in `bytes`, which begin with a whole character: the byte after each break.
    pub(crate) fn line_ends(self, bytes: &[u8]) -> impl Iterator<Item = usize> {
        // Where the byte of the line feed is in its pair, and where the zero.
        let pair = match self {
            Self::Utf8 | Self::Western => None,
            Self::Utf16Little => Some((0, 1)),
            Self::Utf16Big => Some((1, 0)),
        };
        memchr::memchr_iter(b'\n', bytes).filter_map(move |at| {
            let Some((feed, zero)) = pair else {
                return Some(at + 1);
            };
            let start = at.checked_sub(feed)?;
            // Else it is half of some other character.
            let is_break = start.is_multiple_of(2) && bytes.get(start + zero) == Some(&0);
            is_break.then_some(start + 2)
        })
    }

    /// Bytes that belong together: a file is only cut between them.
    pub fn unit(self) -> usize {
        match self {
            Self::Utf8 | Self::Western => 1,
            Self::Utf16Little | Self::Utf16Big => 2,
        }
    }
}

/// Reads text that comes in parts, which may end inside a character or a line break.
#[derive(Clone, Debug, Default)]
pub struct Decoder {
    encoding: Encoding,
    /// The start of a character, or a carriage return: three bytes at most.
    held: Vec<u8>,
}

impl Decoder {
    /// For text in `encoding`.
    pub fn new(encoding: Encoding) -> Self {
        Self {
            encoding,
            held: Vec::new(),
        }
    }

    /// The text of the next part, up to its last whole character.
    pub fn read(&mut self, part: &[u8]) -> String {
        let mut bytes = std::mem::take(&mut self.held);
        bytes.extend_from_slice(part);
        self.held = bytes.split_off(self.whole(&bytes));
        self.encoding.read(&bytes).into_owned()
    }

    fn whole(&self, bytes: &[u8]) -> usize {
        let pairs = bytes.as_chunks::<2>().0;
        let is_first = |high: u8| (0xd8..0xdc).contains(&high);
        let held = match self.encoding {
            Encoding::Western => usize::from(bytes.ends_with(b"\r")),
            Encoding::Utf8 => match std::str::from_utf8(bytes) {
                Ok(_) => usize::from(bytes.ends_with(b"\r")),
                // There may be damage before.
                Err(_) => bytes.utf8_chunks().last().map_or(0, |last| {
                    let cut = last.invalid();
                    let is_cut = std::str::from_utf8(cut).is_err_and(|e| e.error_len().is_none());
                    if is_cut {
                        cut.len()
                    } else {
                        usize::from(bytes.ends_with(b"\r"))
                    }
                }),
            },
            Encoding::Utf16Little | Encoding::Utf16Big => {
                let is_little = self.encoding == Encoding::Utf16Little;
                let holds = pairs.last().is_some_and(|&[a, b]| {
                    let (high, low) = if is_little { (b, a) } else { (a, b) };
                    is_first(high) || (high, low) == (0, b'\r')
                });
                bytes.len() % 2 + if holds { 2 } else { 0 }
            }
        };
        bytes.len() - held
    }
}

/// UTF-16 has a zero in nearly every pair of bytes, always on the same side.
fn utf16_without_mark(look: &[u8]) -> Option<Encoding> {
    let (pairs, _) = look.as_chunks::<2>();
    let zeros = |of: fn(&[u8; 2]) -> bool| pairs.iter().filter(|pair| of(pair)).count();
    let (high, low) = (zeros(|pair| pair[1] == 0), zeros(|pair| pair[0] == 0));
    let controls = pairs
        .iter()
        .filter(|[a, b]| (*a == 0 && *b < 9) || (*b == 0 && *a < 9))
        .count();
    let most = pairs.len() / 2;
    match (high > most, low > most) {
        _ if pairs.len() < 2 || controls > 0 => None,
        (true, false) if low == 0 => Some(Encoding::Utf16Little),
        (false, true) if high == 0 => Some(Encoding::Utf16Big),
        _ => None,
    }
}

fn from_western(byte: u8) -> char {
    byte.checked_sub(0x80)
        .and_then(|at| WESTERN.get(usize::from(at)))
        .copied()
        .unwrap_or(byte as char)
}

fn western(character: char) -> Option<u8> {
    match character {
        '\0'..='\x7f' | '\u{a0}'..='\u{ff}' => Some(character as u8),
        _ => {
            let at = WESTERN.iter().position(|&known| known == character)?;
            Some(0x80 + at as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess(bytes: &[u8]) -> Option<Encoding> {
        Written::of(bytes).map(|written| written.encoding)
    }

    #[test]
    fn every_encoding_comes_back_as_it_was() {
        let text = "Grüße, 5 €\r\nzweite Zeile";
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf16Little,
            Encoding::Utf16Big,
            Encoding::Western,
        ] {
            for has_mark in [false, true] {
                let written = Written { encoding, has_mark };
                if encoding == Encoding::Western && has_mark {
                    continue;
                }
                let bytes = written.write(text).unwrap();
                assert_eq!(Written::of(&bytes), Some(written));
                assert_eq!(written.read(&bytes).as_deref(), Some(text));
            }
        }
        let every: Vec<u8> = (0..=255).collect();
        let western = Written {
            encoding: Encoding::Western,
            has_mark: false,
        };
        assert_eq!(
            western.write(&western.read(&every).unwrap()).unwrap(),
            every
        );
        assert_eq!(western.write("a漢"), Err('漢'));
    }

    #[test]
    fn data_is_not_taken_for_text() {
        assert_eq!(guess(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\0"), None);
        assert_eq!(guess(&[0; 100]), None);
        assert_eq!(guess(&[0, 1, 0, 2, 0, 3, 0, 4]), None, "sound");
        let noise: Vec<u8> = (0..500_u32).map(|n| (n * 7919 % 255) as u8 + 1).collect();
        assert_eq!(guess(&noise), None);
        assert_eq!(guess(b""), Some(Encoding::Utf8));
    }

    #[test]
    fn half_a_character_is_no_line_break() {
        // U+0A0A and U+0A41 have the byte of a line feed in them.
        for encoding in [Encoding::Utf16Little, Encoding::Utf16Big] {
            let written = Written {
                encoding,
                has_mark: false,
            };
            let bytes = written.write("\u{a0a}\n\u{a41}\n").unwrap();
            assert_eq!(encoding.line_ends(&bytes).collect::<Vec<_>>(), [4, 8]);
        }
    }

    /// However a text is cut up, it is read the same.
    #[test]
    fn parts_of_a_text_are_put_together() {
        let text = "aé漢🚀\r\nb\rc\n";
        for encoding in [Encoding::Utf8, Encoding::Utf16Little, Encoding::Utf16Big] {
            let written = Written {
                encoding,
                has_mark: false,
            };
            let bytes = written.write(text).unwrap();
            for size in 1..bytes.len() {
                let mut decoder = Decoder::new(encoding);
                let parts: Vec<_> = bytes.chunks(size).map(|part| decoder.read(part)).collect();
                assert_eq!(parts.concat(), text, "{encoding} by {size}");
                assert!(parts.iter().all(|part| !part.ends_with('\r')));
            }
        }
        let mut decoder = Decoder::new(Encoding::Utf8);
        assert_eq!(decoder.read(b"\xffa\xe6\xbc"), "\u{fffd}a");
        assert_eq!(decoder.read(b"\xa2\xff"), "漢\u{fffd}");
        assert_eq!(decoder.read(b"b"), "b");
    }

    #[test]
    fn a_little_damage_leaves_text_what_it_is() {
        assert_eq!(
            guess("Größe und Grüße \u{1b}[0m".as_bytes()),
            Some(Encoding::Utf8)
        );
        let mut damaged = "Größe und Grüße, schöne".as_bytes().to_vec();
        damaged.push(0xff);
        assert_eq!(guess(&damaged), Some(Encoding::Utf8));
        let written = Written::of(&damaged).unwrap();
        assert_eq!(written.read(&damaged), None, "not to be written back");
        assert_eq!(
            guess(b"Gr\xf6\xdfe und Gr\xfc\xdfe"),
            Some(Encoding::Western)
        );
        // The look ends inside a character.
        let long = format!("{}é", "x".repeat(LOOK - 1));
        assert_eq!(guess(long.as_bytes()), Some(Encoding::Utf8));
        // Half a pair at the end, or half a character, cannot be kept.
        let written = Written::of(b"\xff\xfea\0b").unwrap();
        assert_eq!(written.read(b"\xff\xfea\0b"), None);
        assert_eq!(written.read(b"\xff\xfe\x00\xd8"), None);
    }
}
