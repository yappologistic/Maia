//! A row of the screen while programs may still write to it.

use std::sync::Arc;

use crate::cell::{Cell, Colour, Looks, Style};

/// Marks kept for one character. Languages need two or three; a flood of them is not text.
const MOST_MARKS: usize = 8;

/// A hyperlink over columns `from..to`. A cell is linked only while it is flagged as well, so
/// text written over one leaves it.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub from: u16,
    pub to: u16,
    pub address: Arc<str>,
}

/// How a row ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Edge {
    /// The line ends with it.
    #[default]
    Ends,
    /// The text reached the edge and goes on in the next row.
    RunsOn,
    /// The same, but the last column was left empty: the wide character that comes next did
    /// not fit in it.
    RunsOnShort,
}

impl Edge {
    pub(crate) fn runs_on(self) -> bool {
        self != Self::Ends
    }
}

/// What few rows have.
#[derive(Clone, Debug, Default)]
struct Extras {
    links: Vec<Link>,
    /// Combining marks by the column of the character they belong to, in the order they came.
    marks: Vec<(u16, char)>,
}

/// One row, as wide as the screen.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    cells: Vec<Cell>,
    /// Every cell from here on is `Cell::BLANK`, so clearing and keeping a short line is quick.
    used: usize,
    /// All of it is printable ASCII in the plain style.
    plain: bool,
    pub edge: Edge,
    /// Which version of its content this is, unique among all rows of the terminal. Zero when
    /// it changed since a number was last given.
    pub stamp: u64,
    extras: Option<Box<Extras>>,
}

impl Row {
    pub(crate) fn new(columns: usize) -> Self {
        Self {
            cells: vec![Cell::BLANK; columns],
            used: 0,
            plain: true,
            edge: Edge::Ends,
            stamp: 0,
            extras: None,
        }
    }

    pub(crate) fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The cells that may hold something.
    pub(crate) fn used(&self) -> &[Cell] {
        self.cells.get(..self.used).unwrap_or_default()
    }

    /// The cells up to the last one there is something to see in.
    pub(crate) fn trimmed(&self) -> &[Cell] {
        let used = self.used();
        let end = used
            .iter()
            .rposition(|cell| !cell.is_empty())
            .map_or(0, |last| last + 1);
        used.get(..end).unwrap_or_default()
    }

    pub(crate) fn is_plain(&self) -> bool {
        self.plain
    }

    pub(crate) fn cell(&self, column: usize) -> Cell {
        self.cells.get(column).copied().unwrap_or(Cell::BLANK)
    }

    /// Makes it an empty row with this background.
    pub(crate) fn clear(&mut self, paper: Colour) {
        self.edge = Edge::Ends;
        self.extras = None;
        if let Some(used) = self.cells.get_mut(..self.used) {
            used.fill(Cell::BLANK);
        }
        self.used = 0;
        self.plain = true;
        self.stamp = 0;
        if paper != Colour::Default {
            self.fill(0, self.cells.len(), Cell::erased(paper));
        }
    }

    /// Writes printable ASCII at `column`; it must fit.
    pub(crate) fn write_ascii(&mut self, column: usize, text: &[u8], style: Style) {
        let end = column + text.len();
        self.part_wide(column);
        self.part_wide(end.saturating_sub(1));
        let Some(cells) = self.cells.get_mut(column..end) else {
            return;
        };
        for (cell, &byte) in cells.iter_mut().zip(text) {
            *cell = Cell {
                character: byte as char,
                style,
            };
        }
        self.wrote(end, style == Style::PLAIN);
    }

    /// Writes one character that takes `width` columns, one or two; it must fit.
    pub(crate) fn write(&mut self, column: usize, character: char, width: usize, style: Style) {
        self.part_wide(column);
        if width == 2 {
            self.part_wide(column + 1);
            self.set(
                column,
                Cell {
                    character,
                    style: Style {
                        looks: style.looks.with(Looks::WIDE),
                        ..style
                    },
                },
            );
            self.set(
                column + 1,
                Cell {
                    character: ' ',
                    style: Style {
                        looks: style.looks.with(Looks::SPACER),
                        ..style
                    },
                },
            );
        } else {
            self.set(column, Cell { character, style });
        }
        self.wrote(
            column + width,
            width == 1 && character.is_ascii() && style == Style::PLAIN,
        );
    }

    fn set(&mut self, column: usize, cell: Cell) {
        if let Some(place) = self.cells.get_mut(column) {
            *place = cell;
        }
    }

    fn wrote(&mut self, end: usize, plain: bool) {
        self.used = self.used.max(end.min(self.cells.len()));
        self.plain &= plain;
        self.stamp = 0;
        if end >= self.cells.len() {
            // That it runs on is said again when the next character wraps.
            self.edge = Edge::Ends;
        }
    }

    /// Fills columns `from..to` and blanks the other half of a wide character it cuts.
    pub(crate) fn fill(&mut self, from: usize, to: usize, with: Cell) {
        let to = to.min(self.cells.len());
        if from >= to {
            return;
        }
        self.stamp = 0;
        if to == self.cells.len() {
            self.edge = Edge::Ends;
        }
        self.part_wide(from);
        self.part_wide(to - 1);
        if with == Cell::BLANK {
            if let Some(cells) = self.cells.get_mut(from..to.min(self.used).max(from)) {
                cells.fill(with);
            }
            if to >= self.used {
                self.used = self.used.min(from);
            }
            if self.used == 0 {
                (self.plain, self.extras) = (true, None);
            }
            return;
        }
        if let Some(cells) = self.cells.get_mut(from..to) {
            cells.fill(with);
        }
        self.wrote(to, false);
    }

    /// Makes room for `count` cells at `column`; what is pushed over the edge is gone.
    pub(crate) fn insert(&mut self, column: usize, count: usize, with: Cell) {
        let columns = self.cells.len();
        let count = count.min(columns.saturating_sub(column));
        if count == 0 {
            return;
        }
        self.part_wide_before(column);
        if let Some(cells) = self.cells.get_mut(column..) {
            cells.rotate_right(count);
            if let Some(room) = cells.get_mut(..count) {
                room.fill(with);
            }
        }
        self.move_extras(column, |at| Some(at + count).filter(|&at| at < columns));
        self.halve_at_edge();
        self.used = columns.min(self.used.max(column) + count);
        self.moved(with);
    }

    /// Takes `count` cells out at `column` and lets the rest follow.
    pub(crate) fn remove(&mut self, column: usize, count: usize, with: Cell) {
        let columns = self.cells.len();
        let count = count.min(columns.saturating_sub(column));
        if count == 0 {
            return;
        }
        self.part_wide_before(column);
        self.part_wide_before(column + count);
        if let Some(cells) = self.cells.get_mut(column..) {
            cells.rotate_left(count);
            let kept = cells.len() - count;
            if let Some(room) = cells.get_mut(kept..) {
                room.fill(with);
            }
        }
        self.move_extras(column, |at| {
            at.checked_sub(count).filter(|&at| at >= column)
        });
        self.moved(with);
    }

    /// Cells moved, and `with` took the room they left.
    fn moved(&mut self, with: Cell) {
        (self.edge, self.stamp) = (Edge::Ends, 0);
        if with != Cell::BLANK {
            (self.used, self.plain) = (self.cells.len(), false);
        }
    }

    /// Writing over half of a wide character blanks its other half.
    fn part_wide(&mut self, column: usize) {
        if self.plain {
            return;
        }
        let looks = self.cell(column).style.looks;
        let other = if looks.has(Looks::SPACER) {
            column.checked_sub(1)
        } else {
            looks.has(Looks::WIDE).then_some(column + 1)
        };
        if let Some(other) = other {
            self.set(other, self.cell(other).halved());
        }
    }

    /// Blanks a wide character that has one half on each side of `column`.
    fn part_wide_before(&mut self, column: usize) {
        if column > 0 && self.cell(column).style.looks.has(Looks::SPACER) {
            self.set(column - 1, self.cell(column - 1).halved());
            self.set(column, self.cell(column).halved());
        }
    }

    /// A wide character that lost its right half over the edge is gone.
    fn halve_at_edge(&mut self) {
        let last = self.cells.len().saturating_sub(1);
        if self.cell(last).style.looks.has(Looks::WIDE) {
            self.set(last, self.cell(last).halved());
        }
    }

    fn move_extras(&mut self, from: usize, to: impl Fn(usize) -> Option<usize>) {
        let Some(extras) = &mut self.extras else {
            return;
        };
        let place = |at: u16| {
            if usize::from(at) < from {
                Some(usize::from(at))
            } else {
                to(at.into())
            }
        };
        extras.marks = extras
            .marks
            .iter()
            .filter_map(|&(at, mark)| Some((place(at)? as u16, mark)))
            .collect();
        // Cells inserted or taken out inside a link part it: each piece moves by itself.
        let mut links = Vec::with_capacity(extras.links.len());
        for link in &extras.links {
            for at in link.from..link.to {
                if let Some(at) = place(at) {
                    join(&mut links, at as u16, at as u16 + 1, &link.address);
                }
            }
        }
        extras.links = links;
    }

    /// Links columns `from..to`; the cells were written already, with their flag.
    pub(crate) fn link(&mut self, from: usize, to: usize, address: &Arc<str>) {
        let (from, to) = (from as u16, to as u16);
        let links = &mut self.extras.get_or_insert_default().links;
        if links
            .last()
            .is_some_and(|last| last.to == from && Arc::ptr_eq(&last.address, address))
        {
            return join(links, from, to, address);
        }
        // Written over others, it leaves them what is outside it.
        let mut kept = Vec::with_capacity(links.len() + 1);
        for link in links.drain(..) {
            for (a, b) in [(link.from, link.to.min(from)), (link.from.max(to), link.to)] {
                if a < b {
                    kept.push(Link {
                        from: a,
                        to: b,
                        address: Arc::clone(&link.address),
                    });
                }
            }
        }
        kept.push(Link {
            from,
            to,
            address: Arc::clone(address),
        });
        *links = kept;
    }

    /// The hyperlink at `column`.
    pub(crate) fn link_at(&self, column: usize) -> Option<&Link> {
        if !self.cell(column).style.looks.has(Looks::LINKED) {
            return None;
        }
        self.links()
            .iter()
            .find(|link| (link.from..link.to).contains(&(column as u16)))
    }

    pub(crate) fn links(&self) -> &[Link] {
        self.extras.as_ref().map_or(&[], |extras| &extras.links)
    }

    /// Adds a combining mark to the character at `column`.
    pub(crate) fn mark(&mut self, column: usize, mark: char) {
        let column = if self.cell(column).style.looks.has(Looks::SPACER) {
            column.saturating_sub(1)
        } else {
            column
        };
        let Some(cell) = self.cells.get_mut(column) else {
            return;
        };
        let marked = cell.style.looks.has(Looks::MARKED);
        cell.style.looks = cell.style.looks.with(Looks::MARKED);
        let marks = &mut self.extras.get_or_insert_default().marks;
        if !marked {
            // Those of a character that was here before.
            marks.retain(|&(at, _)| usize::from(at) != column);
        }
        if marks
            .iter()
            .filter(|&&(at, _)| usize::from(at) == column)
            .count()
            < MOST_MARKS
        {
            marks.push((column as u16, mark));
        }
        self.used = self.used.max(column + 1);
        (self.plain, self.stamp) = (false, 0);
    }

    /// The marks drawn with the character at `column`.
    pub(crate) fn marks(&self, column: usize) -> impl Iterator<Item = char> + '_ {
        let marked = self.cell(column).style.looks.has(Looks::MARKED);
        let marks = self
            .extras
            .as_ref()
            .filter(|_| marked)
            .map_or(&[][..], |extras| &extras.marks);
        marks
            .iter()
            .filter(move |&&(at, _)| usize::from(at) == column)
            .map(|&(_, mark)| mark)
    }

    /// Fits it to another width without wrapping.
    pub(crate) fn resize(&mut self, columns: usize) {
        self.cells.resize(columns, Cell::BLANK);
        self.halve_at_edge();
        self.used = self.used.min(columns);
        self.stamp = 0;
    }

    /// The cells whose characters are its text: without the blanks it ends in, unless the line
    /// runs on, where they are part of it.
    pub(crate) fn said(&self) -> &[Cell] {
        match self.edge {
            Edge::Ends => self.trimmed(),
            Edge::RunsOn => &self.cells,
            Edge::RunsOnShort => self.cells.split_last().map_or(&[], |(_, before)| before),
        }
    }

    /// Adds the character of the cell at `column` and its marks; nothing for the right half
    /// of a wide one.
    pub(crate) fn push_character(&self, column: usize, cell: Cell, out: &mut Vec<u8>) {
        if cell.style.looks.has(Looks::SPACER) {
            return;
        }
        if cell.character.is_ascii() {
            out.push(cell.character as u8);
        } else {
            out.extend_from_slice(cell.character.encode_utf8(&mut [0; 4]).as_bytes());
        }
        if cell.style.looks.has(Looks::MARKED) {
            let mark = |mark: char| out.extend_from_slice(mark.encode_utf8(&mut [0; 4]).as_bytes());
            self.marks(column).for_each(mark);
        }
    }
}

/// Adds `from..to` to `links`, to the last one when it goes on from it.
fn join(links: &mut Vec<Link>, from: u16, to: u16, address: &Arc<str>) {
    match links.last_mut() {
        Some(last) if last.to == from && Arc::ptr_eq(&last.address, address) => last.to = to,
        _ => links.push(Link {
            from,
            to,
            address: Arc::clone(address),
        }),
    }
}
