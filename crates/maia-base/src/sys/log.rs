//! What is left behind by a program that ended against its will.

use std::path::PathBuf;

/// A line for the crash log: the time and the number of what ended it. Made without allocating,
/// as whoever writes it cannot trust the program any more.
pub(crate) struct Line {
    text: [u8; 64],
    start: usize,
}

impl Line {
    /// "`now` `what` `number`" and a line end.
    pub(crate) fn new(now: u64, what: &str, number: u64) -> Self {
        let mut line = Self {
            text: [0; 64],
            start: 64,
        };
        // Written from the end.
        line.put(b'\n');
        line.number(number);
        line.words(what);
        line.number(now);
        line
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        self.text.get(self.start..).unwrap_or_default()
    }

    fn put(&mut self, byte: u8) {
        self.start = self.start.saturating_sub(1);
        if let Some(slot) = self.text.get_mut(self.start) {
            *slot = byte;
        }
    }

    fn number(&mut self, mut number: u64) {
        loop {
            self.put(b'0' + (number % 10) as u8);
            number /= 10;
            if number == 0 {
                return;
            }
        }
    }

    fn words(&mut self, words: &str) {
        self.put(b' ');
        for &byte in words.as_bytes().iter().rev() {
            self.put(byte);
        }
        self.put(b' ');
    }
}

/// Where the crash log is.
pub(crate) fn path() -> PathBuf {
    crate::paths::state_dir().join("crash.log")
}

#[cfg(test)]
mod tests {
    use super::Line;

    #[test]
    fn a_line_says_when_and_what() {
        let line = Line::new(1_790_000_000, "fatal signal", 11);
        assert_eq!(line.bytes(), b"1790000000 fatal signal 11\n");
        assert_eq!(Line::new(0, "x", 0).bytes(), b"0 x 0\n");
    }
}
