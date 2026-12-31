//! Puts paragraphs and tables together as Markdown.

use super::super::chapter::escaped;
use super::super::epub::MOST_TEXT;

/// Of a table, this much is shown. A sheet can have a million rows.
const MOST_ROWS: usize = 200;
pub(super) const MOST_COLUMNS: usize = 26;
/// Tables in cells of others, one in the other. What is deeper is written into the last of them.
const MOST_NESTED: usize = 12;
/// Letters of a cell in a table, whose cells stand beside each other.
pub(super) const MOST_IN_CELL: usize = 300;

/// A table, row by row.
#[derive(Debug, Default)]
pub(super) struct Table {
    rows: Vec<Vec<String>>,
    /// The row that is being written.
    row: Vec<String>,
    /// The bytes in it, and whether something had no room.
    bytes: usize,
    is_cut: bool,
    /// How many columns the last cell takes, where it takes more than one.
    span: usize,
    /// A cell has more words than are shown in one.
    has_long: bool,
    /// The last cell is one of those.
    is_long: bool,
    /// The same paragraph by paragraph, as if there were no table.
    loose: String,
}

impl Table {
    /// A new cell behind the last one.
    pub(super) fn cell(&mut self) {
        self.fill();
        // What stands behind the last column goes into one more, which is not shown.
        self.is_cut |= self.row.iter().skip(MOST_COLUMNS).any(|it| !it.is_empty());
        self.row.truncate(MOST_COLUMNS);
        self.row.push(String::new());
        self.is_long = false;
    }

    /// Leaves the room free that the last cell takes beside its own.
    fn fill(&mut self) {
        for _ in 1..std::mem::take(&mut self.span) {
            self.row.push(String::new());
        }
    }

    /// Has the last cell `times` times in all.
    pub(super) fn repeat(&mut self, times: usize) {
        let last = self.row.last().cloned().unwrap_or_default();
        // The same is written again and again, which has to end with the table.
        let times = if self.is_full() { 1 } else { times };
        for _ in 1..times {
            // Rows are filled up with empty ones to the end of the sheet.
            if self.row.len() >= MOST_COLUMNS {
                self.is_cut |= !last.is_empty();
                return;
            }
            self.bytes += last.len();
            self.row.push(last.clone());
        }
    }

    /// Adds `words` to the last cell. In a broken table they may come before there is one.
    pub(super) fn write(&mut self, words: &str) {
        if self.row.is_empty() {
            self.cell();
        }
        let Some(cell) = self.row.last_mut() else {
            return;
        };
        // It has all that it takes.
        if words.is_empty() || self.is_long {
            return;
        }
        if !cell.is_empty() {
            cell.push(' ');
        }
        let room = MOST_IN_CELL.saturating_sub(cell.chars().count());
        let before = cell.len();
        cell.extend(words.chars().take(room));
        if words.chars().nth(room).is_some() {
            cell.push('…');
            (self.is_long, self.has_long) = (true, true);
        }
        self.bytes += cell.len() - before;
    }

    /// The last cell is as wide as this many.
    pub(super) fn span(&mut self, wide: usize) {
        self.span = wide.min(MOST_COLUMNS);
    }

    /// Puts `words` into the column `at`, which is not before the last cell.
    pub(super) fn put(&mut self, at: usize, words: &str) {
        if at >= MOST_COLUMNS {
            self.is_cut |= !words.is_empty();
            return;
        }
        while self.row.len() <= at {
            self.row.push(String::new());
            self.is_long = false;
        }
        self.write(words);
    }

    /// Ends the row, which is `times` times there. One without words is left out.
    pub(super) fn end_row(&mut self, times: usize) {
        self.fill();
        let mut row = std::mem::take(&mut self.row);
        if row.len() > MOST_COLUMNS {
            self.is_cut |= row.last().is_some_and(|cell| !cell.is_empty());
            row.truncate(MOST_COLUMNS);
        }
        if row.iter().all(String::is_empty) {
            return;
        }
        for _ in 0..times {
            if self.is_full() {
                self.is_cut = true;
                return;
            }
            // Also what the marks between the cells take.
            self.bytes += row.len() * 3;
            self.rows.push(row.clone());
        }
    }

    /// Whether rows were left out because it takes no more.
    pub(super) fn is_cut(&self) -> bool {
        self.is_cut && self.is_full()
    }

    /// Whether it takes no more rows.
    pub(super) fn is_full(&self) -> bool {
        self.rows.len() >= MOST_ROWS || self.bytes > MOST_TEXT / 2
    }

    /// Its words one after the other, for a table in a cell of another one.
    fn words(&self) -> String {
        let cells = self.rows.iter().flatten();
        let cells: Vec<&str> = cells
            .map(String::as_str)
            .filter(|cell| !cell.is_empty())
            .collect();
        cells.join(" ")
    }

    /// Whether it only puts a letter or a form in its place, whose paragraphs are to be read one
    /// after the other.
    fn is_layout(&self) -> bool {
        let is_wide =
            |row: &Vec<String>| row.iter().filter(|cell| !cell.is_empty()).nth(1).is_some();
        self.has_long || !self.rows.iter().any(is_wide)
    }

    /// As Markdown, its first row as the head. Nothing for one without words.
    pub(super) fn markdown(&self) -> String {
        let begins = |row: &Vec<String>| row.iter().position(|cell| !cell.is_empty());
        let Some(first) = self.rows.iter().filter_map(begins).min() else {
            return String::new();
        };
        let ends = |row: &Vec<String>| row.iter().rposition(|cell| !cell.is_empty());
        let last = self.rows.iter().filter_map(ends).max().unwrap_or(first);
        let mut out = String::with_capacity(self.bytes + 64);
        for (at, row) in self.rows.iter().enumerate() {
            for column in first..=last {
                let cell = row.get(column).map(String::as_str).unwrap_or_default();
                out.extend(["| ", escaped(cell).as_str(), " "]);
            }
            out.push_str("|\n");
            if at == 0 {
                out.push_str(&"| --- ".repeat(last - first + 1));
                out.push_str("|\n");
            }
        }
        out.push('\n');
        if self.is_cut {
            out.push_str("*There is more in this table than is shown here.*\n\n");
        }
        out
    }
}

/// A document as it is read, from its first word to the last.
#[derive(Debug, Default)]
pub(super) struct Writer {
    out: String,
    words: String,
    /// The level of the heading that the words are, and whether they are an item of a list.
    pub(super) heading: Option<usize>,
    pub(super) is_item: bool,
    /// Whether it is a sheet, whose tables are tables whatever is in them.
    pub(super) is_sheet: bool,
    /// The tables that are open, one in a cell of the other.
    tables: Vec<Table>,
    /// Those that are open and too deep to be told apart.
    deeper: usize,
}

impl Writer {
    /// More of the paragraph.
    pub(super) fn add(&mut self, text: &str) {
        self.words.push_str(text);
    }

    /// Ends the paragraph.
    pub(super) fn end(&mut self) {
        let words = self.take_words();
        if words.is_empty() {
            return;
        }
        let out = match self.tables.last_mut() {
            Some(table) => {
                table.write(&words);
                &mut table.loose
            }
            None => &mut self.out,
        };
        if out.len() > MOST_TEXT {
            return;
        }
        match self.heading {
            Some(level) => out.extend(["#".repeat(level.clamp(1, 6)).as_str(), " "]),
            None if self.is_item => out.push_str("- "),
            None => {}
        }
        out.extend([escaped(&words).as_str(), "\n\n"]);
    }

    /// Ends the paragraph and gives it back instead of writing it.
    pub(super) fn take_words(&mut self) -> String {
        let words = std::mem::take(&mut self.words);
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The table that is open.
    pub(super) fn table(&mut self) -> Option<&mut Table> {
        self.tables.last_mut()
    }

    pub(super) fn begin_table(&mut self) {
        self.end();
        if self.tables.len() < MOST_NESTED {
            self.tables.push(Table::default());
        } else {
            self.deeper += 1;
        }
    }

    pub(super) fn end_table(&mut self) {
        self.end();
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let Some(mut table) = self.tables.pop() else {
            return;
        };
        table.end_row(1);
        // In a sheet the cells are what it is about, and there is nothing loose.
        let markdown = if table.is_layout() && !self.is_sheet {
            std::mem::take(&mut table.loose)
        } else {
            table.markdown()
        };
        let out = match self.tables.last_mut() {
            Some(around) => {
                around.write(&table.words());
                &mut around.loose
            }
            None => &mut self.out,
        };
        if out.len() <= MOST_TEXT {
            out.push_str(&markdown);
        }
    }

    /// Whether there is as much as is shown.
    pub(super) fn is_full(&self) -> bool {
        self.out.len() > MOST_TEXT
    }

    /// All of it as Markdown.
    pub(super) fn finish(mut self) -> String {
        self.deeper = 0;
        while !self.tables.is_empty() {
            self.end_table();
        }
        self.end();
        self.out
    }
}

/// How deep one is in parts that are not shown.
#[derive(Debug, Default)]
pub(super) struct Hidden(usize);

impl Hidden {
    /// One of these parts begins or ends.
    pub(super) fn tag(&mut self, tag: &super::super::xml::Tag<'_>) {
        if tag.closes {
            self.0 = self.0.saturating_sub(1);
        } else if !tag.empty {
            self.0 += 1;
        }
    }

    pub(super) fn is(&self) -> bool {
        self.0 > 0
    }
}
