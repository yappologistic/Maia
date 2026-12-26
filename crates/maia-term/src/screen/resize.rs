//! Fitting the screen to another size.

use std::collections::VecDeque;

use super::{Cursor, Screen, Size};
use crate::history::History;
use crate::row::{Edge, Row};

impl Screen {
    /// Fits it to another size. Blank rows below the cursor go first, then the top ones go into
    /// the history, and growing brings them back. At another width the main screen's text is
    /// wrapped anew, history included; the program on the alternate screen draws itself again.
    pub fn resize(&mut self, size: Size) {
        let size = size.sane();
        if size == self.size() {
            return;
        }
        let (columns, rows) = (usize::from(size.columns), usize::from(size.rows));
        self.changes += 1;
        self.drawn.renumbered();
        let same_width = columns == self.columns;
        let (main, cursor) = match &mut self.behind {
            Some(behind) => {
                fit(&mut self.rows, rows, columns, &mut self.cursor);
                (&mut behind.rows, &mut behind.cursor)
            }
            None => (&mut self.rows, &mut self.cursor),
        };
        if same_width {
            fit_main(main, rows, columns, cursor, &mut self.history);
        } else {
            wrap(main, rows, columns, cursor, &mut self.history);
        }
        self.columns = columns;
        (self.top, self.bottom) = (0, rows - 1);
        self.keep_cursor_inside();
        self.scrolled = self.scrolled.min(self.history());
    }
}

/// How many rows to drop below the cursor and above it to get from `have` rows to `want`.
fn surplus(have: usize, want: usize, cursor: usize) -> (usize, usize) {
    let too_many = have.saturating_sub(want);
    let below = too_many.min(have.saturating_sub(cursor + 1));
    (below, too_many - below)
}

/// Cuts the alternate screen to size, or adds to it.
fn fit(rows: &mut VecDeque<Row>, count: usize, columns: usize, cursor: &mut Cursor) {
    let (below, above) = surplus(rows.len(), count, cursor.y);
    rows.truncate(rows.len() - below);
    rows.drain(..above);
    cursor.y = cursor.y.saturating_sub(above);
    for row in rows.iter_mut() {
        row.resize(columns);
    }
    rows.resize_with(count, || Row::new(columns));
}

/// The same for the main one, whose rows go into the history and come back from it.
fn fit_main(
    rows: &mut VecDeque<Row>,
    count: usize,
    columns: usize,
    cursor: &mut Cursor,
    history: &mut History,
) {
    let (below, above) = surplus(rows.len(), count, cursor.y);
    rows.truncate(rows.len() - below);
    rows.drain(..above).for_each(|row| history.push(&row));
    cursor.y = cursor.y.saturating_sub(above);
    while rows.len() < count
        && let Some(row) = history.pop(columns)
    {
        rows.push_front(row);
        cursor.y += 1;
    }
    rows.resize_with(count, || Row::new(columns));
}

/// Wraps the main screen and its history to `columns`. The cursor stays at its place in its
/// line, and the text under it on the screen with it, as much as fits.
fn wrap(
    rows: &mut VecDeque<Row>,
    count: usize,
    columns: usize,
    cursor: &mut Cursor,
    history: &mut History,
) {
    // Blank rows under the cursor are room, not text.
    while rows.len() > cursor.y + 1
        && rows
            .back()
            .is_some_and(|row| row.edge == Edge::Ends && row.trimmed().is_empty())
    {
        rows.pop_back();
    }
    let at = history.next() + cursor.y as u64;
    rows.drain(..).for_each(|row| history.push(&row));
    let (number, column) = history.wrap(columns, (at, cursor.x));
    history.truncate(number + count as u64);
    while rows.len() < count
        && let Some(row) = history.pop(columns)
    {
        rows.push_front(row);
    }
    (cursor.x, cursor.y) = (column, number.saturating_sub(history.next()) as usize);
    rows.resize_with(count, || Row::new(columns));
}
