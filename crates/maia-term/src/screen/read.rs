//! What the screen and its history show: the view, the text between two places, words, lines
//! and matches. Places are given by the lasting number of their row, so they stay on their text
//! while output scrolls.

use std::borrow::Cow;
use std::sync::Arc;

use maia_base::text::Needle;

use super::{CursorShape, Screen, Size};
use crate::cell::Looks;
use crate::history::Block;
use crate::line::Line;
use crate::row::Row;

/// Rows looked at each way for the line one is part of. No real line needs more.
const LINE_ROWS: u64 = 64;

/// A cell: the lasting number of its row, and its column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    /// The number of the row, which it keeps until the width changes.
    pub row: u64,
    /// The column, from zero.
    pub column: usize,
}

/// Text from one cell to another, both of them included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    /// The first cell.
    pub from: Place,
    /// The last one.
    pub to: Place,
}

impl Span {
    /// The text between two cells, whichever comes first.
    pub fn new(one: Place, other: Place) -> Self {
        Self {
            from: one.min(other),
            to: one.max(other),
        }
    }

    /// The columns of row `row` that are part of it, the last one included; `None` for a row
    /// outside of it.
    pub fn columns(&self, row: u64) -> Option<(usize, usize)> {
        let inside = (self.from.row..=self.to.row).contains(&row);
        let first = if row == self.from.row {
            self.from.column
        } else {
            0
        };
        let last = if row == self.to.row {
            self.to.column
        } else {
            usize::MAX
        };
        inside.then_some((first, last))
    }
}

/// Where the cursor is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// Its column.
    pub column: u16,
    /// The view's row it is in.
    pub row: u16,
    /// The look the program asked for.
    pub shape: CursorShape,
}

/// What there is to draw.
#[derive(Clone, Debug)]
pub struct View {
    /// Columns and rows of the screen.
    pub size: Size,
    /// The rows in view, top first; as many as the screen has.
    pub lines: Vec<Arc<Line>>,
    /// The lasting number of the first of them.
    pub first: u64,
    /// The cursor, when it is shown and in view.
    pub cursor: Option<Cursor>,
    /// Rows the view is scrolled back.
    pub scrolled: usize,
    /// Rows there are above the screen.
    pub history: usize,
    /// Whether a full-screen program shows the alternate screen.
    pub alternate: bool,
    /// See [`Screen::changes`].
    pub changes: u64,
}

/// Rows as one line of text, with the cell each character is in.
#[derive(Debug, Default)]
pub(crate) struct Spelled {
    pub text: String,
    pub spots: Vec<Spot>,
}

/// Where a character of a [`Spelled`] is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    /// Where it starts in the text.
    pub byte: usize,
    pub place: Place,
    /// One or two.
    pub columns: usize,
}

impl Spot {
    /// The last cell it takes.
    pub(crate) fn last(&self) -> Place {
        Place {
            column: self.place.column + self.columns - 1,
            ..self.place
        }
    }

    fn covers(&self, place: Place) -> bool {
        self.place.row == place.row
            && (self.place.column..self.place.column + self.columns).contains(&place.column)
    }
}

impl Spelled {
    /// The character a cell is part of, by its index.
    pub(crate) fn index_at(&self, place: Place) -> Option<usize> {
        self.spots.iter().position(|spot| spot.covers(place))
    }

    /// The cells of characters `from..=to`.
    pub(crate) fn span(&self, from: usize, to: usize) -> Option<Span> {
        Some(Span {
            from: self.spots.get(from)?.place,
            to: self.spots.get(to)?.last(),
        })
    }
}

impl Screen {
    /// How many rows there are above the screen.
    pub fn history(&self) -> usize {
        if self.is_alternate() {
            0
        } else {
            self.history.len()
        }
    }

    /// Bytes the rows above the screen take. See [`HISTORY_BYTES`](crate::HISTORY_BYTES).
    pub fn history_size(&self) -> usize {
        self.history.size()
    }

    /// How many rows the view is scrolled back.
    pub fn scrolled(&self) -> usize {
        self.scrolled
    }

    /// Scrolls the view back by `rows`, or toward the newest ones when it is negative.
    pub fn scroll(&mut self, rows: isize) {
        self.scrolled = self
            .scrolled
            .saturating_add_signed(rows)
            .min(self.history());
    }

    /// Scrolls so that row `number` is in view, a third from the top if it was not.
    pub fn show(&mut self, number: u64) {
        let rows = self.rows.len() as u64;
        let first = self.first_in_view();
        if !(first..first + rows).contains(&number) {
            let above = (self.history.next() + rows / 3).saturating_sub(number);
            self.scrolled = (above as usize).min(self.history());
        }
    }

    fn first_in_view(&self) -> u64 {
        self.history.next() - self.scrolled as u64
    }

    /// The number of the oldest row there is.
    pub(super) fn oldest(&self) -> u64 {
        self.history.next() - self.history() as u64
    }

    /// The number after that of the last row.
    pub(super) fn end(&self) -> u64 {
        self.history.next() + self.rows.len() as u64
    }

    /// What there is to draw now. Lines that did not change are the ones handed out before.
    pub fn view(&mut self) -> View {
        let (rows, first) = (self.rows.len(), self.first_in_view());
        let old = self.scrolled.min(rows);
        let (history, columns) = (&self.history, self.columns);
        let read = |number| {
            history
                .at(number)
                .map_or_else(|| Row::new(columns), |(block, at)| block.row(at, columns))
        };
        let lines = self
            .drawn
            .view((first, old), read, self.rows.iter_mut().take(rows - old));
        let row = self.cursor.y + self.scrolled;
        let cursor = (self.modes.cursor_shown && row < rows).then_some(Cursor {
            column: self.cursor.x as u16,
            row: row as u16,
            shape: self.shape,
        });
        View {
            size: self.size(),
            lines,
            first,
            cursor,
            scrolled: self.scrolled,
            history: self.history(),
            alternate: self.is_alternate(),
            changes: self.changes,
        }
    }

    pub(super) fn read(&self, number: u64) -> Option<Cow<'_, Row>> {
        if number < self.oldest() {
            return None;
        }
        match number.checked_sub(self.history.next()) {
            Some(y) => self.rows.get(y as usize).map(Cow::Borrowed),
            None => self
                .history
                .at(number)
                .map(|(block, at)| Cow::Owned(block.row(at, self.columns))),
        }
    }

    /// The text of a span, with a line break after each row but those that run on.
    pub fn text(&self, span: Span) -> String {
        let mut text = Vec::new();
        for number in span.from.row.max(self.oldest())..=span.to.row.min(self.end() - 1) {
            let (first, last) = span.columns(number).unwrap_or_default();
            let is_last = number == span.to.row;
            let from = text.len();
            let kept = (!is_last && first == 0)
                .then(|| self.history.at(number))
                .flatten();
            let runs_on = if let Some((block, at)) = kept {
                text.extend_from_slice(block.row_text(at).as_bytes());
                block.edge(at).runs_on()
            } else {
                let Some(row) = self.read(number) else {
                    continue;
                };
                let cells = row.said().iter().enumerate();
                for (column, cell) in cells.take(last.saturating_add(1)).skip(first) {
                    row.push_character(column, *cell, &mut text);
                }
                row.edge.runs_on()
            };
            if is_last || !runs_on {
                let blanks = text
                    .iter()
                    .skip(from)
                    .rev()
                    .take_while(|byte| **byte == b' ')
                    .count();
                text.truncate(text.len() - blanks);
            }
            if !is_last && !runs_on {
                text.push(b'\n');
            }
        }
        String::from_utf8(text).unwrap_or_default()
    }

    /// The line the cursor is in, up to the cursor.
    pub(crate) fn before_cursor(&self) -> String {
        let row = self.history.next() + self.cursor.y as u64;
        let Some(last) = self.cursor.x.checked_sub(1) else {
            return String::new();
        };
        let from = Place {
            row: self.line_of(row).0,
            column: 0,
        };
        self.text(Span {
            from,
            to: Place { row, column: last },
        })
    }

    /// Everything there is, from the oldest row to the last.
    pub fn everything(&self) -> Span {
        let last = Place {
            row: self.end() - 1,
            column: self.columns - 1,
        };
        Span {
            from: Place {
                row: self.oldest(),
                column: 0,
            },
            to: last,
        }
    }

    fn runs_on(&self, number: u64) -> bool {
        match number.checked_sub(self.history.next()) {
            Some(y) => self
                .rows
                .get(y as usize)
                .is_some_and(|row| row.edge.runs_on()),
            None => {
                number >= self.oldest()
                    && self
                        .history
                        .at(number)
                        .is_some_and(|(block, at)| block.edge(at).runs_on())
            }
        }
    }

    /// The first and last row of the line that row `number` is part of.
    pub(super) fn line_of(&self, number: u64) -> (u64, u64) {
        let (mut first, mut last) = (number, number);
        while number - first < LINE_ROWS && first > 0 && self.runs_on(first - 1) {
            first -= 1;
        }
        while last - number < LINE_ROWS && last + 1 < self.end() && self.runs_on(last) {
            last += 1;
        }
        (first, last)
    }

    /// The whole line that row `number` is part of, as one text.
    pub(crate) fn spell(&self, number: u64) -> Spelled {
        let (first, last) = self.line_of(number);
        let mut text = Vec::new();
        let mut spots = Vec::new();
        for number in first..=last {
            let Some(row) = self.read(number) else {
                continue;
            };
            let cells = if number == last {
                row.cells()
            } else {
                row.said()
            };
            for (column, cell) in cells.iter().enumerate() {
                if cell.style.looks.has(Looks::SPACER) {
                    continue;
                }
                spots.push(Spot {
                    byte: text.len(),
                    place: Place {
                        row: number,
                        column,
                    },
                    columns: cell.columns(),
                });
                row.push_character(column, *cell, &mut text);
            }
        }
        Spelled {
            text: String::from_utf8(text).unwrap_or_default(),
            spots,
        }
    }

    /// The word at a cell, as a double click takes it: letters, digits and what paths and
    /// addresses are written with; else a run of blanks, or the one other character.
    pub fn word(&self, place: Place) -> Option<Span> {
        let line = self.spell(place.row);
        let at = line.index_at(place)?;
        let class = |index: usize| {
            let spot = line.spots.get(index)?;
            line.text
                .get(spot.byte..)?
                .chars()
                .next()
                .map(|character| (Class::of(character), character))
        };
        let (kind, _) = class(at)?;
        let (mut from, mut to) = (at, at);
        if kind != Class::Other {
            let same = |index: usize| class(index).is_some_and(|(other, _)| other == kind);
            while from > 0 && same(from - 1) {
                from -= 1;
            }
            while same(to + 1) {
                to += 1;
            }
            // Not the full stop or comma of the sentence it ends.
            while to > at && class(to).is_some_and(|(_, character)| ".,:;?!".contains(character)) {
                to -= 1;
            }
        }
        line.span(from, to)
    }

    /// The whole line a row is part of, as a triple click takes it.
    pub fn line(&self, number: u64) -> Span {
        let (first, last) = self.line_of(number);
        Span {
            from: Place {
                row: first,
                column: 0,
            },
            to: Place {
                row: last,
                column: self.columns - 1,
            },
        }
    }

    /// The address of the hyperlink at a cell, and the cells of its row that are part of it.
    pub(crate) fn hyperlink(&self, place: Place) -> Option<(Arc<str>, Span)> {
        let row = self.read(place.row)?;
        let link = row.link_at(place.column)?;
        let at = |column: u16| Place {
            row: place.row,
            column: column.into(),
        };
        Some((
            Arc::clone(&link.address),
            Span {
                from: at(link.from),
                to: at(link.to.saturating_sub(1)),
            },
        ))
    }

    /// Where `needle` occurs, oldest first. A line that ran over several rows is searched as
    /// one. When there are more than `most`, those are the newest.
    pub fn find(&self, needle: &Needle, most: usize) -> Vec<Span> {
        // The line that goes on from the history to the screen is searched with the screen.
        let next = self.history.next();
        let (tail, _) = self.line_of(next);
        let mut block = Block::new();
        for number in tail..self.end() {
            if let Some(row) = self.read(number) {
                block.push(&row);
            }
        }
        let mut found = Vec::new();
        let mut parts = Vec::new();
        let mut add = |first: u64, block: &Block, before: u64| {
            block.find(needle, &mut found);
            let at = |(row, column): (usize, usize)| Place {
                row: first + row as u64,
                column,
            };
            let spans = found.drain(..).map(|(from, to)| Span {
                from: at(from),
                to: at(to),
            });
            parts.push(
                spans
                    .filter(|span| span.from.row < before)
                    .collect::<Vec<_>>(),
            );
            parts.iter().map(Vec::len).sum::<usize>() < most
        };
        if add(tail, &block, u64::MAX) && !self.is_alternate() {
            for (first, block) in self.history.blocks().rev() {
                if !add(first, block, tail) {
                    break;
                }
            }
        }
        let count: usize = parts.iter().map(Vec::len).sum();
        parts
            .into_iter()
            .rev()
            .flatten()
            .skip(count.saturating_sub(most))
            .collect()
    }
}

/// What a double click tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Blank,
    Word,
    Other,
}

impl Class {
    fn of(character: char) -> Self {
        match character {
            ' ' => Self::Blank,
            c if c.is_alphanumeric() || "_-./~:@%+#?&=".contains(c) => Self::Word,
            _ => Self::Other,
        }
    }
}
