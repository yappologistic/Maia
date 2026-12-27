//! Delimited text (CSV, TSV and their like) as rows and columns.

mod parse;
#[cfg(test)]
mod tests;

use std::borrow::Cow;

use maia_base::say;
use maia_base::text::columns_of;

use parse::{MOST_COLUMNS, Records};

/// Rows that are kept of a file.
pub const MOST_ROWS: usize = 100_000;
/// Rows that are looked at to tell a column of numbers.
const SAMPLED: usize = 2000;
/// Bytes that are looked at to tell the delimiter, and the records in them.
const SAMPLE: (usize, usize) = (64 << 10, 40);
/// Bytes shown of one cell.
const SHOWN: usize = 2000;

/// A table. Its cells have the whole text; [`one_line`] makes of it what fits in a row.
#[derive(Clone, Debug, Default)]
pub struct Table {
    records: Records,
    has_titles: bool,
    columns: usize,
    is_numeric: Vec<bool>,
    is_part: bool,
}

/// Whether the first record has the titles of the columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Titles {
    /// It has.
    First,
    /// It is a row as any other.
    None,
    /// It has, unless there is a number in it.
    Guess,
}

/// What cells were picked by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Themselves, from one corner to the other.
    Cells,
    /// The numbers of their rows.
    Rows,
    /// The titles of their columns.
    Columns,
    /// "Select All".
    All,
}

/// Cells that are selected: all between two corners, each a row and a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cells {
    /// Where it began.
    pub anchor: (usize, usize),
    /// The corner that moves.
    pub head: (usize, usize),
    /// What they were picked by.
    pub by: By,
}

impl Table {
    /// Reads a file, by its text and its name. `is_cut` tells that the file goes on after it.
    pub fn read(text: String, name: &str, is_cut: bool) -> Self {
        let delimiter = delimiter_of(&text, name);
        Self::split(text, delimiter, Titles::Guess, is_cut)
    }

    /// Reads text whose delimiter is known.
    pub fn split(text: String, delimiter: u8, titles: Titles, is_cut: bool) -> Self {
        // One more than is shown, as one may be the titles.
        let mut records = Records::read(text, delimiter, MOST_ROWS + 1);
        let first = records.record(0);
        let has_titles = match titles {
            Titles::First => !first.is_empty(),
            Titles::None => false,
            Titles::Guess => {
                let is_word = |cell: &(u32, u32)| !is_number(records.cell(*cell));
                records.ends.len() > 1 && first.iter().all(is_word)
            }
        };
        let is_over = records.ends.len() - usize::from(has_titles) > MOST_ROWS;
        if is_over {
            records.ends.truncate(MOST_ROWS);
        }
        let count = records.ends.len();
        let columns = (0..count)
            .map(|at| records.record(at).len())
            .max()
            .unwrap_or(0);
        let mut table = Self {
            is_part: is_cut || is_over || records.is_part,
            records,
            has_titles,
            columns,
            is_numeric: Vec::new(),
        };
        table.is_numeric = table.numeric();
        table
    }

    /// Which columns have numbers, and nothing else but empty cells.
    fn numeric(&self) -> Vec<bool> {
        let mut has_number = vec![false; self.columns];
        let mut has_other = vec![false; self.columns];
        for row in 0..self.rows().min(SAMPLED) {
            for (column, &cell) in self.record(row).iter().enumerate() {
                let text = self.records.cell(cell).trim();
                let mark = match text {
                    "" => continue,
                    _ if is_number(text) => &mut has_number,
                    _ => &mut has_other,
                };
                if let Some(mark) = mark.get_mut(column) {
                    *mark = true;
                }
            }
        }
        let both = has_number.into_iter().zip(has_other);
        both.map(|(number, other)| number && !other).collect()
    }

    fn record(&self, row: usize) -> &[(u32, u32)] {
        self.records.record(row + usize::from(self.has_titles))
    }

    /// Rows, without the titles.
    pub fn rows(&self) -> usize {
        self.records.ends.len() - usize::from(self.has_titles)
    }

    /// Columns of the longest row.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// The text of a cell; nothing where a row is shorter than others.
    pub fn cell(&self, row: usize, column: usize) -> &str {
        let cell = self.record(row).get(column);
        cell.map_or("", |&cell| self.records.cell(cell))
    }

    /// What the file calls a column; `None` when it has no titles.
    pub fn title(&self, column: usize) -> Option<&str> {
        let titles = self.has_titles.then(|| self.records.record(0))?;
        Some(
            titles
                .get(column)
                .map_or("", |&cell| self.records.cell(cell)),
        )
    }

    /// The title of a column, or its letter as in a spreadsheet.
    pub fn heading(&self, column: usize) -> Cow<'_, str> {
        self.title(column)
            .map_or_else(|| Cow::Owned(letters(column)), one_line)
    }

    /// Whether a column has only numbers, which stand at its right.
    pub fn is_numeric(&self, column: usize) -> bool {
        self.is_numeric.get(column).copied().unwrap_or(false)
    }

    /// How wide each column should be, in characters: as wide as its title and its first cells,
    /// though neither tiny nor too wide.
    pub fn widths(&self) -> Vec<usize> {
        const LOOKED_AT: usize = 400;
        const WIDTHS: (usize, usize) = (3, 40);
        // No more is needed of a long text.
        let width = |text: &str| {
            let start = text.floor_char_boundary(4 * WIDTHS.1);
            columns_of(&one_line(text.get(..start).unwrap_or(text)))
        };
        let titles = (0..self.columns).map(|column| width(&self.heading(column)));
        let mut widths: Vec<_> = titles.collect();
        for row in 0..self.rows().min(LOOKED_AT) {
            for (widest, &cell) in widths.iter_mut().zip(self.record(row)) {
                *widest = width(self.records.cell(cell)).max(*widest);
            }
        }
        let fits = |width: usize| width.clamp(WIDTHS.0, WIDTHS.1);
        widths.into_iter().map(fits).collect()
    }

    /// Why not everything is there, when it is not.
    pub fn note(&self) -> Option<String> {
        let rows = || format!("First {} rows", say::number(self.rows() as u64));
        let columns = || format!("First {} columns", say::number(MOST_COLUMNS as u64));
        match (self.is_part, self.records.is_narrowed) {
            (true, false) => Some(rows()),
            (false, true) => Some(columns()),
            (true, true) => Some(format!("{}, {}", rows(), columns())),
            (false, false) => None,
        }
    }

    /// The first rows alone, saying so when there are more.
    pub(crate) fn first(mut self, rows: usize) -> Self {
        if self.rows() > rows {
            self.records
                .ends
                .truncate(rows + usize::from(self.has_titles));
            self.is_part = true;
        }
        self
    }

    /// All cells; `None` when there is none.
    pub fn all(&self) -> Option<Cells> {
        let head = (self.rows().checked_sub(1)?, self.columns.checked_sub(1)?);
        Some(Cells {
            anchor: (0, 0),
            head,
            by: By::All,
        })
    }

    /// The selected cells as spreadsheets take them: tabs between them, and quotes around those
    /// that have a tab, a break or a quote themselves. Whole columns bring their titles.
    pub fn selected(&self, cells: &Cells) -> String {
        let ((top, left), (bottom, right)) = cells.corners();
        let mut out = String::new();
        let mut add = |text: &dyn Fn(usize) -> String| {
            if !out.is_empty() {
                out.push('\n');
            }
            for column in left..=right.min(self.columns.saturating_sub(1)) {
                if column > left {
                    out.push('\t');
                }
                out.push_str(&text(column));
            }
        };
        if matches!(cells.by, By::Columns | By::All) && self.has_titles {
            add(&|column| quoted(self.title(column).unwrap_or_default()));
        }
        for row in top..self.rows().min(bottom.saturating_add(1)) {
            add(&|column| quoted(self.cell(row, column)));
        }
        out
    }
}

impl Cells {
    /// The top left corner and the bottom right one.
    pub fn corners(&self) -> ((usize, usize), (usize, usize)) {
        let ((a, b), (c, d)) = (self.anchor, self.head);
        ((a.min(c), b.min(d)), (a.max(c), b.max(d)))
    }

    /// Whether a cell is among them.
    pub fn has(&self, row: usize, column: usize) -> bool {
        let ((top, left), (bottom, right)) = self.corners();
        (top..=bottom).contains(&row) && (left..=right).contains(&column)
    }
}

fn quoted(cell: &str) -> String {
    if cell.contains(['\t', '\n', '\r', '"']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_owned()
    }
}

/// The delimiter of a file: a tab when its name says so, else the one that divides the most of its
/// first records into the same number of fields.
fn delimiter_of(text: &str, name: &str) -> u8 {
    let name = name.to_ascii_lowercase();
    if matches!(name.rsplit('.').next(), Some("tsv" | "tab")) {
        return b'\t';
    }
    let sample = text
        .get(..text.floor_char_boundary(SAMPLE.0))
        .unwrap_or(text);
    let score = |delimiter: u8| {
        let records = Records::read(sample.to_owned(), delimiter, SAMPLE.1);
        let count = records.ends.len();
        let lengths: Vec<_> = (0..count).map(|at| records.record(at).len()).collect();
        let same = |length: usize| lengths.iter().filter(|&&other| other == length).count();
        // A stray comma in a file with semicolons is in fewer of them.
        let best = lengths.iter().map(|&length| (same(length), length)).max();
        best.filter(|&(_, length)| length > 1)
    };
    let mut best = (b',', None);
    for delimiter in *b",\t;|" {
        let score = score(delimiter);
        if score > best.1 {
            best = (delimiter, score);
        }
    }
    best.0
}

/// Whether it is a number as tables have them: with a sign, digits in groups, one point, an
/// exponent, or a percent sign. A date is none.
fn is_number(text: &str) -> bool {
    let unsigned = |text: &str| -> usize { usize::from(text.starts_with(['-', '+'])) };
    let text = text.trim();
    let text = text.get(unsigned(text)..).unwrap_or_default();
    let text = text.strip_suffix('%').unwrap_or(text);
    let (number, exponent) = match text.split_once(['e', 'E']) {
        Some((number, exponent)) => (number, Some(exponent)),
        None => (text, None),
    };
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    number.bytes().any(|byte| byte.is_ascii_digit())
        && number
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'.' | b',' | b'_'))
        && number.bytes().filter(|&byte| byte == b'.').count() <= 1
        && exponent.is_none_or(|text| is_digits(text.get(unsigned(text)..).unwrap_or_default()))
}

/// The text of a cell on one line, with a sign for each break, and cut where it gets too long.
pub fn one_line(text: &str) -> Cow<'_, str> {
    let cut = text.get(..text.floor_char_boundary(SHOWN)).unwrap_or(text);
    if cut.len() == text.len() && !text.contains(['\n', '\r', '\t']) {
        return Cow::Borrowed(text);
    }
    let mut line = cut.replace("\r\n", " ↵ ");
    line = line.replace(['\n', '\r'], " ↵ ").replace('\t', " ");
    if cut.len() < text.len() {
        line.push('…');
    }
    Cow::Owned(line)
}

/// A, B … Z, AA, AB …
fn letters(column: usize) -> String {
    let letter = (b'A' + (column % 26) as u8) as char;
    match (column / 26).checked_sub(1) {
        Some(before) => letters(before) + letter.encode_utf8(&mut [0; 4]),
        None => letter.to_string(),
    }
}
