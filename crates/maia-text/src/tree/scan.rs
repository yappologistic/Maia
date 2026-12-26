//! Going through text byte by byte, for the readers of JSON and TOML.

use super::Wrong;

pub(super) struct Scan<'a> {
    pub(super) text: &'a str,
    pub(super) at: usize,
}

impl<'a> Scan<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        // A mark of the encoding that some editors put first.
        let at = if text.starts_with('\u{feff}') { 3 } else { 0 };
        Self { text, at }
    }

    pub(super) fn rest(&self) -> &'a [u8] {
        self.text.as_bytes().get(self.at..).unwrap_or_default()
    }

    /// The next byte.
    pub(super) fn next(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    /// Goes past `expected` if it comes next.
    pub(super) fn take(&mut self, expected: &[u8]) -> bool {
        let is_next = self.rest().starts_with(expected);
        if is_next {
            self.at += expected.len();
        }
        is_next
    }

    /// Goes past the bytes that `wanted` takes, and gives them.
    pub(super) fn take_while(&mut self, wanted: impl Fn(u8) -> bool) -> &'a str {
        let rest = self.rest();
        let length = rest.iter().position(|&byte| !wanted(byte));
        self.take_bytes(length.unwrap_or(rest.len()))
    }

    /// Goes past `count` bytes and gives them.
    pub(super) fn take_bytes(&mut self, count: usize) -> &'a str {
        let start = self.at;
        self.at += count;
        self.text.get(start..self.at).unwrap_or_default()
    }

    /// Goes to the end of the line, not past its break.
    pub(super) fn skip_line(&mut self) {
        let rest = self.rest();
        self.at += memchr::memchr(b'\n', rest).unwrap_or(rest.len());
    }

    /// A character written as `count` hexadecimal digits.
    pub(super) fn hexadecimal(&mut self, count: usize) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + count)?;
        // `from_str_radix` would take a sign too.
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        self.at += count;
        u32::from_str_radix(digits, 16).ok()
    }

    /// Says what is wrong here.
    pub(super) fn wrong(&self, what: impl Into<String>) -> Wrong {
        let before = self.text.as_bytes().get(..self.at);
        let before = before.unwrap_or(self.text.as_bytes());
        Wrong {
            what: what.into(),
            line: memchr::memchr_iter(b'\n', before).count() + 1,
        }
    }
}
