//! Names as text that can be edited without losing the bytes that are not text.
//!
//! A name is any bytes. Those that are no UTF-8 stand in the text as characters nobody types,
//! from the end of Unicode's private range, and become the same bytes again.

use std::ffi::{OsStr, OsString};

use maia_base::names::from_bytes;

/// Stands for the byte 0.
const FIRST: u32 = 0x10_ff00;

/// A name as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Text {
    pub(super) text: String,
    /// It has bytes that stand in it.
    odd: bool,
}

impl Text {
    pub(super) fn of(name: &OsStr) -> Self {
        if let Some(text) = name.to_str() {
            let text = text.to_owned();
            return Self { text, odd: false };
        }
        let mut text = String::new();
        for chunk in name.as_encoded_bytes().utf8_chunks() {
            text.push_str(chunk.valid());
            let stands = |&byte| char::from_u32(FIRST + u32::from(byte));
            text.extend(chunk.invalid().iter().filter_map(stands));
        }
        Self { text, odd: true }
    }

    /// The name that `text`, made from this one, says.
    pub(super) fn name(&self, text: &str) -> OsString {
        if !self.odd {
            return text.into();
        }
        let mut bytes = Vec::with_capacity(text.len());
        for char in text.chars() {
            match byte(char) {
                Some(byte) => bytes.push(byte),
                None => bytes.extend_from_slice(char.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        from_bytes(bytes)
    }
}

fn byte(char: char) -> Option<u8> {
    u32::from(char)
        .checked_sub(FIRST)
        .and_then(|byte| byte.try_into().ok())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    #[test]
    fn bytes_that_are_no_text_come_back_as_they_were() {
        for name in [
            &b"plain \xc3\xa9.txt"[..],
            b"bad\xff\xfe-\xc3\xa9.txt",
            b"\x80",
        ] {
            let name = OsStr::from_bytes(name);
            let text = Text::of(name);
            assert_eq!(text.name(&text.text), name);
        }
        let text = Text::of(OsStr::from_bytes(b"bad\xff.txt"));
        let changed = text.text.replace("bad", "good");
        assert_eq!(text.name(&changed).as_bytes(), b"good\xff.txt");
        // The same character typed by someone is that character.
        let plain = Text::of(OsStr::new("\u{10ffff}"));
        assert_eq!(plain.name(&plain.text), "\u{10ffff}");
    }
}
