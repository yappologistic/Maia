//! The rows that scrolled off the top of the screen, kept small: their text as UTF-8 in blocks,
//! with the colours beside it only where there are some. A row is where its text ends, so
//! wrapping everything to another width only finds those places again.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

use maia_base::text::{Needle, columns, columns_of};

use crate::cell::{Cell, Looks, Style};
use crate::row::{Edge, Row};

/// Bytes one terminal may keep of what scrolled away: some sixty thousand lines of a build's
/// output. The oldest go first, a block at a time.
pub const HISTORY_BYTES: usize = 4 << 20;

/// Bytes a block holds before the next one starts. Small, so the bound is kept closely.
const BLOCK_BYTES: usize = 32 << 10;

/// Bytes a block holds at most, when a line that has no end keeps it from being closed.
const MOST_BLOCK_BYTES: usize = 4 * BLOCK_BYTES;

/// Text in one style that is not the plain one, by its place in the block's text.
#[derive(Clone, Debug)]
struct Run {
    from: u32,
    to: u32,
    style: Style,
}

/// A hyperlink over part of the block's text.
#[derive(Clone, Debug)]
struct Linked {
    from: u32,
    to: u32,
    address: Arc<str>,
}

/// Where a row's text ends in the block's: past the line break, when it has one.
#[derive(Clone, Copy, Debug)]
struct End {
    at: u32,
    edge: Edge,
}

/// Rows one after another. A line break follows each row that ends its line, so a line that
/// ran over several rows is whole in the text.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    text: Vec<u8>,
    ends: Vec<End>,
    runs: Vec<Run>,
    links: Vec<Linked>,
    /// All of the text is ASCII: a byte is a column.
    ascii: bool,
    /// Columns of the widest row.
    widest: usize,
    /// Some row runs on into the next.
    runs_on: bool,
    /// Bytes the hyperlinks' addresses take.
    addresses: usize,
}

/// A place in a block's text, or past the end of the line it is on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    at: usize,
    /// Columns past the last character of the line.
    beyond: usize,
}

impl Block {
    pub(crate) fn new() -> Self {
        Self {
            text: Vec::new(),
            ends: Vec::new(),
            runs: Vec::new(),
            links: Vec::new(),
            ascii: true,
            widest: 0,
            runs_on: false,
            addresses: 0,
        }
    }

    /// An empty one that will be filled, so it does not have to grow on the way.
    fn with_room() -> Self {
        Self {
            text: Vec::with_capacity(BLOCK_BYTES),
            ..Self::new()
        }
    }

    /// How many rows it has.
    pub(crate) fn len(&self) -> usize {
        self.ends.len()
    }

    /// Bytes it takes, near enough.
    fn size(&self) -> usize {
        self.text.len()
            + self.ends.len() * size_of::<End>()
            + self.runs.len() * size_of::<Run>()
            + self.links.len() * size_of::<Linked>()
            + self.addresses
    }

    pub(crate) fn push(&mut self, row: &Row) {
        let cells = row.said();
        // A wide character at the end is there without its right half.
        let half = cells.last().is_some_and(|cell| cell.columns() == 2);
        self.widest = self.widest.max(cells.len() + usize::from(half));
        if row.is_plain() {
            self.text
                .extend(cells.iter().map(|cell| cell.character as u8));
        } else {
            self.push_styled(row, cells);
        }
        self.end(row.edge);
    }

    fn end(&mut self, edge: Edge) {
        if edge.runs_on() {
            self.runs_on = true;
        } else {
            self.text.push(b'\n');
        }
        self.ends.push(End {
            at: self.text.len() as u32,
            edge,
        });
    }

    /// Adds cells of any kind, those alike at once where they are ASCII.
    fn push_styled(&mut self, row: &Row, cells: &[Cell]) {
        let mut column = 0;
        for alike in cells.chunk_by(|one, next| one.style.chosen() == next.style.chosen()) {
            let from = self.text.len();
            let simple = |cell: &Cell| {
                cell.character.is_ascii() & (cell.style.looks == cell.style.chosen().looks)
            };
            if alike.iter().fold(true, |all, cell| all & simple(cell)) {
                self.text
                    .extend(alike.iter().map(|cell| cell.character as u8));
            } else {
                self.push_cells(row, column, alike);
            }
            let style = alike
                .first()
                .map_or(Style::PLAIN, |cell| cell.style.chosen());
            if style != Style::PLAIN && self.text.len() > from {
                self.push_run(from as u32, self.text.len() as u32, style);
            }
            column += alike.len();
        }
    }

    /// Adds cells one by one, with their marks and links.
    fn push_cells(&mut self, row: &Row, column: usize, cells: &[Cell]) {
        for (column, cell) in (column..).zip(cells) {
            let from = self.text.len();
            row.push_character(column, *cell, &mut self.text);
            self.ascii &= self.text.len() - from == 1;
            if let Some(link) = row.link_at(column) {
                self.push_link(from as u32, self.text.len() as u32, &link.address);
            }
        }
    }

    fn push_run(&mut self, from: u32, to: u32, style: Style) {
        match self.runs.last_mut() {
            Some(last) if last.to == from && last.style == style => last.to = to,
            _ => self.runs.push(Run { from, to, style }),
        }
    }

    fn push_link(&mut self, from: u32, to: u32, address: &Arc<str>) {
        match self.links.last_mut() {
            Some(last) if last.to == from && Arc::ptr_eq(&last.address, address) => last.to = to,
            // The right half of a wide character has no text to be a link.
            _ if from == to => {}
            _ => {
                self.addresses += address.len();
                self.links.push(Linked {
                    from,
                    to,
                    address: Arc::clone(address),
                });
            }
        }
    }

    /// Where the text of row `index` is, without its line break.
    fn range(&self, index: usize) -> Option<Range<usize>> {
        let end = self.ends.get(index)?;
        let from = index
            .checked_sub(1)
            .and_then(|before| self.ends.get(before))
            .map_or(0, |end| end.at);
        Some(from as usize..end.at as usize - usize::from(!end.edge.runs_on()))
    }

    pub(crate) fn edge(&self, index: usize) -> Edge {
        self.ends.get(index).map_or(Edge::Ends, |end| end.edge)
    }

    /// The text of row `index`.
    pub(crate) fn row_text(&self, index: usize) -> &str {
        self.range(index).map_or("", |range| self.str(range))
    }

    fn str(&self, range: Range<usize>) -> &str {
        // Only whole characters are ever added, so this does not fail.
        self.text
            .get(range)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .unwrap_or_default()
    }

    /// Row `index` as cells, `width` of them.
    pub(crate) fn row(&self, index: usize, width: usize) -> Row {
        let mut row = Row::new(width);
        let Some(range) = self.range(index) else {
            return row;
        };
        let mut runs = Within::new(&self.runs, range.start, |run| (run.from, run.to));
        let mut links = Within::new(&self.links, range.start, |link| (link.from, link.to));
        let mut column = 0;
        for (at, character) in self.str(range.clone()).char_indices() {
            let at = range.start + at;
            let columns = columns(character);
            if columns == 0 {
                row.mark(column.max(1) - 1, character);
                continue;
            }
            if column + columns > width {
                break;
            }
            let mut style = runs.at(at).map_or(Style::PLAIN, |run| run.style);
            let link = links.at(at);
            if link.is_some() {
                style.looks = style.looks.with(Looks::LINKED);
            }
            row.write(column, character, columns, style);
            if let Some(link) = link {
                row.link(column, column + columns, &link.address);
            }
            column += columns;
        }
        row.edge = self.edge(index);
        row
    }

    /// Its last row, as cells.
    fn last_row(&self, width: usize) -> Row {
        self.row(self.ends.len().saturating_sub(1), width)
    }

    fn remove_last(&mut self) {
        let from = self
            .ends
            .len()
            .checked_sub(1)
            .and_then(|last| self.range(last))
            .map_or(0, |range| range.start);
        self.text.truncate(from);
        self.ends.pop();
        // Runs and links are in order, so only the last ones can reach past the end now.
        while self
            .runs
            .last()
            .is_some_and(|run| run.from as usize >= from)
        {
            self.runs.pop();
        }
        if let Some(run) = self.runs.last_mut() {
            run.to = run.to.min(from as u32);
        }
        while let Some(link) = self.links.pop_if(|link| link.from as usize >= from) {
            self.addresses = self.addresses.saturating_sub(link.address.len());
        }
        if let Some(link) = self.links.last_mut() {
            link.to = link.to.min(from as u32);
        }
    }

    /// Whether its last line goes on in what is added next.
    fn goes_on(&self) -> bool {
        self.ends.last().is_some_and(|end| end.edge.runs_on())
    }

    /// Gives back the room kept for more.
    fn shrink(&mut self) {
        self.text.shrink_to_fit();
        self.ends.shrink_to_fit();
        self.runs.shrink_to_fit();
        self.links.shrink_to_fit();
    }

    /// The place `column` of row `index` is at, in terms that wrapping anew does not change.
    pub(crate) fn place(&self, index: usize, column: usize) -> Option<Place> {
        let range = self.range(index)?;
        let mut before = 0;
        for (at, character) in self.str(range.clone()).char_indices() {
            before += columns(character);
            if before > column {
                return Some(Place {
                    at: range.start + at,
                    beyond: 0,
                });
            }
        }
        Some(Place {
            at: range.end,
            beyond: column - before,
        })
    }

    /// The row and column of a place, no further right than `width` allows.
    pub(crate) fn find_place(&self, place: Place, width: usize) -> (usize, usize) {
        let mut index = self.ends.partition_point(|end| end.at as usize <= place.at);
        index = index.min(self.ends.len().saturating_sub(1));
        let range = self.range(index).unwrap_or_default();
        let column = columns_of(self.str(range.start..place.at.min(range.end))) + place.beyond;
        (index, column.min(width.saturating_sub(1)))
    }

    /// Cuts its lines into rows of `width` columns.
    fn wrap(&mut self, width: usize) {
        if !self.runs_on && self.widest <= width {
            return;
        }
        let ends = std::mem::take(&mut self.ends);
        (self.widest, self.runs_on) = (0, false);
        let mut from = 0;
        while from < self.text.len() {
            let rest = self.text.get(from..).unwrap_or_default();
            let line = memchr::memchr(b'\n', rest);
            self.wrap_line(from, from + line.unwrap_or(rest.len()), width);
            if let Some(line) = line {
                from += line + 1;
                self.ends.push(End {
                    at: from as u32,
                    edge: Edge::Ends,
                });
            } else {
                // The line goes on in the next block.
                from = self.text.len();
                let edge = ends.last().map_or(Edge::Ends, |end| end.edge);
                self.ends.push(End {
                    at: from as u32,
                    edge,
                });
                self.runs_on = true;
            }
        }
        self.ends.shrink_to_fit();
    }

    /// Adds the ends of the rows of the line at `from..to`, all but the last.
    fn wrap_line(&mut self, from: usize, to: usize, width: usize) {
        if self.ascii {
            self.widest = self.widest.max(width.min(to - from));
            let mut at = from + width;
            while at < to {
                self.ends.push(End {
                    at: at as u32,
                    edge: Edge::RunsOn,
                });
                self.runs_on = true;
                at += width;
            }
            return;
        }
        let mut cuts = Vec::new();
        let (mut column, mut widest) = (0, self.widest);
        for (at, character) in self.str(from..to).char_indices() {
            let columns = columns(character);
            if column + columns > width {
                let edge = if column < width {
                    Edge::RunsOnShort
                } else {
                    Edge::RunsOn
                };
                cuts.push(End {
                    at: (from + at) as u32,
                    edge,
                });
                column = 0;
            }
            column += columns;
            widest = widest.max(column);
        }
        self.widest = widest;
        self.runs_on |= !cuts.is_empty();
        self.ends.append(&mut cuts);
    }

    /// Adds where `needle` occurs, as the first row and column of each match and the last.
    pub(crate) fn find(&self, needle: &Needle, out: &mut Vec<Match>) {
        for from in needle.find_all(&self.text) {
            let to = from + needle.len();
            let last = self.str(from..to).chars().next_back().unwrap_or(' ');
            let (row, column) = self.position(to - last.len_utf8());
            // The right half of a wide character; for a mark, the character it is drawn on.
            out.push((
                self.position(from),
                (row, (column + columns(last)).saturating_sub(1)),
            ));
        }
    }

    /// The row and column of the character that starts at byte `at` of the text.
    fn position(&self, at: usize) -> (usize, usize) {
        let index = self.ends.partition_point(|end| end.at as usize <= at);
        let from = self.range(index).map_or(at, |range| range.start);
        (index, columns_of(self.str(from..at)))
    }
}

/// The first and the last cell of a match in a block, each by row and column.
pub(crate) type Match = ((usize, usize), (usize, usize));

/// Parts of a text that are in order, looked up by places that only go forward.
struct Within<'a, T, F> {
    parts: &'a [T],
    range: F,
}

impl<'a, T, F: Fn(&T) -> (u32, u32)> Within<'a, T, F> {
    fn new(parts: &'a [T], from: usize, range: F) -> Self {
        let before = parts.partition_point(|part| range(part).1 as usize <= from);
        Self {
            parts: parts.get(before..).unwrap_or_default(),
            range,
        }
    }

    fn at(&mut self, at: usize) -> Option<&'a T> {
        while let Some((first, rest)) = self.parts.split_first() {
            let (from, to) = (self.range)(first);
            if at < to as usize {
                return (at >= from as usize).then_some(first);
            }
            self.parts = rest;
        }
        None
    }
}

/// Everything that scrolled away and is still kept. Rows have lasting numbers: one keeps its
/// number while others come and go, until the width changes.
#[derive(Debug)]
pub(crate) struct History {
    /// Full blocks, oldest first, each with the number of its first row.
    full: VecDeque<(u64, Block)>,
    /// Bytes the full blocks take.
    bytes: usize,
    /// The block rows are added to, and the number of its first row.
    open: Block,
    open_first: u64,
}

impl History {
    pub(crate) fn new() -> Self {
        Self {
            full: VecDeque::new(),
            bytes: 0,
            open: Block::new(),
            open_first: 0,
        }
    }

    /// The number of the oldest row kept.
    pub(crate) fn first(&self) -> u64 {
        self.full
            .front()
            .map_or(self.open_first, |(first, _)| *first)
    }

    /// The number the next row that scrolls away gets.
    pub(crate) fn next(&self) -> u64 {
        self.open_first + self.open.len() as u64
    }

    pub(crate) fn len(&self) -> usize {
        (self.next() - self.first()) as usize
    }

    /// Bytes it takes.
    pub(crate) fn size(&self) -> usize {
        self.bytes + self.open.size()
    }

    /// The blocks, oldest first, each with the number of its first row.
    pub(crate) fn blocks(&self) -> impl DoubleEndedIterator<Item = (u64, &Block)> {
        let full = self.full.iter().map(|(first, block)| (*first, block));
        full.chain([(self.open_first, &self.open)])
    }

    /// The block that has row `number`, and which of its rows that is.
    pub(crate) fn at(&self, number: u64) -> Option<(&Block, usize)> {
        if number >= self.next() {
            return None;
        }
        if number >= self.open_first {
            return Some((&self.open, (number - self.open_first) as usize));
        }
        let index = self
            .full
            .partition_point(|(first, _)| *first <= number)
            .checked_sub(1)?;
        let (first, block) = self.full.get(index)?;
        Some((block, (number - first) as usize))
    }

    pub(crate) fn push(&mut self, row: &Row) {
        self.start_block();
        self.open.push(row);
    }

    /// Starts another block when the open one is full. A line is kept whole in one, unless it
    /// is huge.
    fn start_block(&mut self) {
        let size = self.open.size();
        if size < BLOCK_BYTES || (size < MOST_BLOCK_BYTES && self.open.goes_on()) {
            return;
        }
        let next = self.next();
        let mut block = std::mem::replace(&mut self.open, Block::with_room());
        block.shrink();
        self.bytes += block.size();
        self.full
            .push_back((std::mem::replace(&mut self.open_first, next), block));
        self.make_room();
    }

    /// Lets the oldest go until the open block fits, however large it gets.
    fn make_room(&mut self) {
        while self.bytes + self.open.size().max(MOST_BLOCK_BYTES) > HISTORY_BYTES {
            let Some((_, oldest)) = self.full.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(oldest.size());
        }
    }

    /// Takes the newest row back, as cells of `width` columns.
    pub(crate) fn pop(&mut self, width: usize) -> Option<Row> {
        let row = self.open_newest()?.last_row(width);
        self.open.remove_last();
        Some(row)
    }

    /// The open block with at least one row, while there is any row at all.
    fn open_newest(&mut self) -> Option<&Block> {
        if self.open.len() == 0 {
            let (first, block) = self.full.pop_back()?;
            self.bytes = self.bytes.saturating_sub(block.size());
            (self.open_first, self.open) = (first, block);
        }
        Some(&self.open)
    }

    /// Lets the newest rows go until `next` is the number of the next one.
    pub(crate) fn truncate(&mut self, next: u64) {
        while self.next() > next && self.open_newest().is_some() {
            self.open.remove_last();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.open_first = self.next();
        self.open = Block::new();
        (self.full, self.bytes) = (VecDeque::new(), 0);
    }

    /// Wraps everything to `width` columns. Returns where the cell at `mark`, a row's number and
    /// a column, went.
    pub(crate) fn wrap(&mut self, width: usize, mark: (u64, usize)) -> (u64, usize) {
        let mut next = self.first();
        let mut moved = (next, 0);
        let full = self.full.iter_mut().map(|(first, block)| (first, block));
        for (first, block) in full.chain([(&mut self.open_first, &mut self.open)]) {
            let index = mark.0.checked_sub(*first).map(|index| index as usize);
            let place = index.and_then(|index| block.place(index, mark.1));
            block.wrap(width);
            *first = next;
            if let Some(place) = place {
                let (row, column) = block.find_place(place, width);
                moved = (next + row as u64, column);
            }
            next += block.len() as u64;
        }
        self.bytes = self.full.iter().map(|(_, block)| block.size()).sum();
        self.make_room();
        moved
    }
}
