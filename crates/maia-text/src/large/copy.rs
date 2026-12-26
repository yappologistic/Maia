//! Taking text out of a large file.

use std::ops::Range;
use std::sync::Arc;

use maia_base::work::lock;

use super::blocks::Block;
use super::scan::read_at;
use super::{Shared, View};
use crate::encoding::Encoding;
use crate::select::Selection;

/// Bytes that are copied at most. Programs that get more from the clipboard tend to hang.
pub const MOST_COPIED: usize = 32 << 20;

/// Text that was taken from a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    /// The text, with `\n` between its lines.
    pub text: String,
    /// There was more than [`MOST_COPIED`].
    pub is_cut: bool,
}

/// Reads from a large file, whatever is shown of it. It waits for the disk, so it is for a worker.
#[derive(Clone)]
pub struct Reader(Arc<Shared>);

impl Reader {
    pub(super) fn new(shared: Arc<Shared>) -> Self {
        Self(shared)
    }

    /// The selected lines, whole, also where they are cut when they are shown.
    pub fn text(&self, selection: &Selection) -> Copied {
        let View::Lines(encoding) = self.0.view else {
            return Copied::default();
        };
        let (first, last) = selection.ends();
        let Some(start) = self.start_of(first.line as u64) else {
            return Copied::default();
        };
        let end = self.start_of(last.line as u64);
        let whole = end.unwrap_or(self.0.size).saturating_sub(start);
        let bytes = self.read(start..start + whole.min(MOST_COPIED as u64));
        let mut text = encoding.read(&bytes).into_owned();
        // What the selection leaves out of the first line, and of the last, which comes after.
        let mut skipped = first.byte;
        let mut is_cut = whole > MOST_COPIED as u64;
        if let Some(end) = end.filter(|_| !is_cut) {
            let tail = self.line_from(end, last.byte, encoding);
            let length = tail.floor_char_boundary(last.byte);
            text.push_str(tail.get(..length).unwrap_or_default());
            skipped = skipped.min(memchr::memchr(b'\n', text.as_bytes()).unwrap_or(text.len()));
        } else if end.is_none() && text.ends_with('\n') {
            // The break at the end of the file has no line after it.
            text.pop();
        }
        text.drain(..text.floor_char_boundary(skipped));
        if memchr::memchr(b'\r', text.as_bytes()).is_some() {
            text = text.replace("\r\n", "\n");
        }
        if text.len() > MOST_COPIED {
            text.truncate(text.floor_char_boundary(MOST_COPIED));
            is_cut = true;
        }
        Copied { text, is_cut }
    }

    /// Bytes as pairs of digits, or as what can be read of them.
    pub fn bytes(&self, bytes: Range<u64>, as_text: bool) -> Copied {
        // Two digits and a space for each.
        let most = (MOST_COPIED / if as_text { 1 } else { 3 }) as u64;
        let end = bytes.end.min(self.0.size);
        let length = end.saturating_sub(bytes.start);
        let found = self.read(bytes.start..bytes.start + length.min(most));
        Copied {
            text: if as_text {
                readable(&found)
            } else {
                hex(&found)
            },
            is_cut: length > most,
        }
    }

    /// Where a line begins. `None` past the last.
    fn start_of(&self, line: u64) -> Option<u64> {
        let View::Lines(encoding) = self.0.view else {
            return None;
        };
        let (number, before) = lock(&self.0.index).block_with(line)?;
        let mut block = Block::read(&self.0.file, number, self.0.block);
        block.find_lines(self.0.block, encoding);
        let start = *block.starts.get((line - before) as usize)?;
        Some(number * self.0.block + u64::from(start))
    }

    /// At least `length` bytes of the text of the line that begins at `start`, if it has them.
    fn line_from(&self, start: u64, length: usize, encoding: Encoding) -> String {
        // A character may take more bytes in the file than in memory, though never twice as many.
        let length = length.min(MOST_COPIED).saturating_mul(2) + 4;
        let bytes = self.read(start..start + length as u64);
        let end = encoding.line_ends(&bytes).next().unwrap_or(bytes.len());
        let line = bytes.get(..end).unwrap_or(&bytes);
        encoding
            .read(super::without_end(line, encoding))
            .into_owned()
    }

    fn read(&self, bytes: Range<u64>) -> Vec<u8> {
        let end = bytes.end.min(self.0.size);
        let mut out = vec![0; end.saturating_sub(bytes.start) as usize];
        let length = read_at(&self.0.file, &mut out, bytes.start);
        out.truncate(length);
        out
    }
}

/// Bytes as pairs of digits with a space between them.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digit = |half: u8| {
        DIGITS
            .get(usize::from(half))
            .map_or('?', |&digit| digit as char)
    };
    let mut out = String::with_capacity(bytes.len() * 3);
    for &byte in bytes {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(digit(byte >> 4));
        out.push(digit(byte & 15));
    }
    out
}

/// Bytes as the letters they stand for, and a dot for each that stands for none.
pub fn readable(bytes: &[u8]) -> String {
    let letter = |&byte: &u8| match byte {
        b' '..=b'~' => byte as char,
        _ => '.',
    };
    bytes.iter().map(letter).collect()
}
