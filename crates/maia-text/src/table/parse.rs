//! Splitting text into records and fields.

/// Fields that are kept, eight bytes each. More than this nobody scrolls through.
const MOST_CELLS: usize = 2_000_000;
/// Columns that are kept. Spreadsheets have as many at most.
pub(super) const MOST_COLUMNS: usize = 16_384;

/// Records of fields, in one text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Records {
    /// The text that was split, followed by the fields that are written otherwise in it.
    pub(super) text: String,
    /// Where each field begins, and its length.
    pub(super) cells: Vec<(u32, u32)>,
    /// Where the cells of each record end.
    pub(super) ends: Vec<u32>,
    /// There was more than was kept.
    pub(super) is_part: bool,
    /// Some records had more fields than are kept.
    pub(super) is_narrowed: bool,
}

impl Records {
    /// Splits `text` at `delimiter`, as RFC 4180 has it: a field in double quotes may have the
    /// delimiter, line breaks and doubled quotes in it. Ends after `most` records.
    pub(super) fn read(mut text: String, delimiter: u8, most: usize) -> Self {
        // Places are kept in four bytes.
        text.truncate(text.floor_char_boundary(u32::MAX as usize / 2));
        let mut reader = Reader {
            text: text.as_bytes(),
            delimiter,
            at: 0,
            rewritten: String::new(),
        };
        let mut records = Self::default();
        while reader.at < reader.text.len() {
            if records.ends.len() >= most || records.cells.len() >= MOST_CELLS {
                records.is_part = true;
                break;
            }
            let first = records.cells.len();
            loop {
                let (cell, end) = reader.field();
                if records.cells.len() - first < MOST_COLUMNS {
                    records.cells.push(cell);
                } else {
                    records.is_narrowed = true;
                }
                if end == End::Record {
                    break;
                }
            }
            // A blank line is no record.
            if records
                .cells
                .get(first..)
                .is_some_and(|cells| matches!(cells, [(_, 0)]))
            {
                records.cells.truncate(first);
            } else {
                records.ends.push(records.cells.len() as u32);
            }
        }
        let rewritten = reader.rewritten;
        text.push_str(&rewritten);
        records.text = text;
        records
    }

    pub(super) fn record(&self, at: usize) -> &[(u32, u32)] {
        let end_of = |at: usize| self.ends.get(at).map(|&end| end as usize);
        let start = at.checked_sub(1).and_then(end_of).unwrap_or(0);
        let cells = end_of(at).and_then(|end| self.cells.get(start..end));
        cells.unwrap_or_default()
    }

    pub(super) fn cell(&self, (start, length): (u32, u32)) -> &str {
        let range = start as usize..(start + length) as usize;
        self.text.get(range).unwrap_or_default()
    }
}

/// What a field ends at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Field,
    Record,
}

struct Reader<'a> {
    text: &'a [u8],
    delimiter: u8,
    at: usize,
    rewritten: String,
}

impl Reader<'_> {
    fn field(&mut self) -> ((u32, u32), End) {
        let cell = if self.text.get(self.at) == Some(&b'"') {
            self.quoted()
        } else {
            self.plain()
        };
        let end = match self.text.get(self.at) {
            Some(&byte) if byte == self.delimiter => End::Field,
            Some(b'\r') if self.text.get(self.at + 1) == Some(&b'\n') => {
                self.at += 1;
                End::Record
            }
            _ => End::Record,
        };
        self.at += 1;
        // After a delimiter there is one more field, even at the end of the text.
        (cell, end)
    }

    /// Up to the next delimiter or line break.
    fn plain(&mut self) -> (u32, u32) {
        let start = self.at;
        let rest = self.text.get(start..).unwrap_or_default();
        let length = memchr::memchr3(self.delimiter, b'\n', b'\r', rest);
        self.at += length.unwrap_or(rest.len());
        (start as u32, (self.at - start) as u32)
    }

    fn quoted(&mut self) -> (u32, u32) {
        self.at += 1;
        let start = self.at;
        let mut is_rewritten = false;
        let mut part = start;
        let new = self.rewritten.len();
        loop {
            let rest = self.text.get(self.at..).unwrap_or_default();
            let Some(quote) = memchr::memchr(b'"', rest) else {
                // It is never closed: the rest of the text is in it.
                self.at = self.text.len();
                break;
            };
            self.at += quote;
            if self.text.get(self.at + 1) != Some(&b'"') {
                break;
            }
            // Two quotes stand for one: up to the first, then on after the second.
            is_rewritten = true;
            self.keep(part..self.at + 1);
            self.at += 2;
            part = self.at;
        }
        let end = self.at;
        self.at = (self.at + 1).min(self.text.len());
        let next = self.text.get(self.at);
        let is_over = next.is_none_or(|byte| [self.delimiter, b'\n', b'\r'].contains(byte));
        if is_over && !is_rewritten {
            return (start as u32, (end - start) as u32);
        }
        self.keep(part..end);
        // Some write on after the closing quote. That belongs to the field too.
        let (start, length) = self.plain();
        self.keep(start as usize..(start + length) as usize);
        let at = self.text.len() + new;
        (at as u32, (self.rewritten.len() - new) as u32)
    }

    fn keep(&mut self, range: std::ops::Range<usize>) {
        // Cut at quotes, delimiters and breaks, which are whole characters.
        let part = self.text.get(range).unwrap_or_default();
        self.rewritten.push_str(&String::from_utf8_lossy(part));
    }
}
