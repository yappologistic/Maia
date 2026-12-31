//! The screen of a terminal: what the programs in it drew, and the part of xterm that shells
//! and full-screen programs (editors, pagers, monitors) rely on. [`control`] carries out
//! control sequences, [`write`] puts text down, [`resize`] fits it to another size and
//! [`read`] gives out what it shows.

pub(crate) mod control;
#[cfg(test)]
mod hostile;
pub(crate) mod read;
mod resize;
#[cfg(test)]
mod tests;
mod write;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::cell::{Cell, Style};
use crate::history::History;
use crate::line::Drawn;
use crate::mouse::Mouse;
use crate::row::Row;

/// Columns and rows of a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Characters in a row.
    pub columns: u16,
    /// Rows on the screen.
    pub rows: u16,
}

impl Size {
    /// The least a program can draw on, and more than any display shows: rows are made ahead,
    /// so a wrong size must not ask for all memory.
    pub(crate) fn sane(self) -> Self {
        Self {
            columns: self.columns.clamp(2, 2000),
            rows: self.rows.clamp(1, 1000),
        }
    }
}

/// The look a program asked the cursor to have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    /// The whole cell.
    #[default]
    Block,
    /// A line under it.
    Underline,
    /// A line on its left.
    Bar,
}

/// Which characters `` ` `` to `~` stand for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Letters {
    #[default]
    Ascii,
    /// Box drawing, as ncurses uses it.
    Lines,
}

#[derive(Clone, Copy, Debug, Default)]
struct Cursor {
    x: usize,
    y: usize,
    /// How the next character is drawn.
    style: Style,
    letters: Letters,
}

/// The switches programs flip.
#[derive(Clone, Copy, Debug)]
struct Modes {
    /// Text goes on in the next row at the edge.
    wrap: bool,
    /// Text pushes what is after it to the right.
    insert: bool,
    /// Rows count from the top of the scrolling region.
    origin: bool,
    cursor_shown: bool,
    /// Arrow keys send the other sequences.
    application_cursor: bool,
    bracketed_paste: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            wrap: true,
            insert: false,
            origin: false,
            cursor_shown: true,
            application_cursor: false,
            bracketed_paste: false,
        }
    }
}

/// The main screen while the alternate one is shown.
#[derive(Debug)]
struct Behind {
    rows: VecDeque<Row>,
    cursor: Cursor,
}

/// What the programs in one terminal drew.
#[derive(Debug)]
pub struct Screen {
    columns: usize,
    /// The rows on screen, top first.
    rows: VecDeque<Row>,
    /// What scrolled off the main screen.
    history: History,
    behind: Option<Behind>,
    cursor: Cursor,
    saved: Cursor,
    /// The cursor is past the last column: the next character starts a new row.
    wrap_next: bool,
    /// The scrolling region: its first and last row.
    top: usize,
    bottom: usize,
    modes: Modes,
    shape: CursorShape,
    mouse: Mouse,
    title: String,
    /// The folder the shell said it is in.
    folder: Option<PathBuf>,
    /// How many prompts for a new command the shell marked.
    prompts: u64,
    /// Whether it marked one since the screen was reset: another shell may be there since.
    marks: bool,
    /// The lasting number of the row with the last of them, when no command was sent since and it
    /// was one of a shell that was started here and asked to mark them.
    asked: Option<u64>,
    /// Answers to the program's questions, to be sent to it.
    replies: Vec<u8>,
    /// How many rows the view is scrolled back.
    scrolled: usize,
    /// The character written last, which a program may ask to have repeated.
    last: char,
    /// The hyperlink the next text belongs to.
    link: Option<Arc<str>>,
    /// Counts changes, so a search knows whether it is still right.
    changes: u64,
    /// The lines given out last, to hand the same ones out again.
    drawn: Drawn,
}

impl Screen {
    /// An empty screen.
    pub fn new(size: Size) -> Self {
        let size = size.sane();
        let (columns, rows) = (usize::from(size.columns), usize::from(size.rows));
        Self {
            columns,
            rows: (0..rows).map(|_| Row::new(columns)).collect(),
            history: History::new(),
            behind: None,
            cursor: Cursor::default(),
            saved: Cursor::default(),
            wrap_next: false,
            top: 0,
            bottom: rows - 1,
            modes: Modes::default(),
            shape: CursorShape::Block,
            mouse: Mouse::default(),
            title: String::new(),
            folder: None,
            prompts: 0,
            marks: false,
            asked: None,
            replies: Vec::new(),
            scrolled: 0,
            last: ' ',
            link: None,
            changes: 0,
            drawn: Drawn::default(),
        }
    }

    /// Its size now.
    pub fn size(&self) -> Size {
        Size {
            columns: self.columns as u16,
            rows: self.rows.len() as u16,
        }
    }

    /// Whether a full-screen program shows the alternate screen, which keeps no history.
    pub fn is_alternate(&self) -> bool {
        self.behind.is_some()
    }

    /// The title a program gave the terminal; empty while none did.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The folder the shell said it is in, when it says so.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// How many prompts for a new command the shell marked; `None` for one that does not mark
    /// them, as far as is known.
    pub(crate) fn marked(&self) -> Option<u64> {
        self.marks.then_some(self.prompts)
    }

    /// A command was sent to the shell, so it asks for none until its next prompt. How many it
    /// marked before.
    pub(crate) fn command_sent(&mut self) -> u64 {
        self.asked = None;
        self.prompts
    }

    /// Whether the shell on this terminal asks for a command for certain, and not one on another
    /// computer or in a container. Once the cursor has left the row it was asked on, the shell has
    /// taken a command that was typed before its prompt came.
    pub(crate) fn is_asked_by_ours(&self) -> bool {
        self.asked == Some(self.cursor_row())
    }

    /// The lasting number of the row the cursor is on.
    fn cursor_row(&self) -> u64 {
        self.history.next() + self.cursor.y as u64
    }

    /// Whether arrow keys are to be sent the way full-screen programs ask for.
    pub fn application_cursor(&self) -> bool {
        self.modes.application_cursor
    }

    /// Whether a paste is to be marked as one.
    pub fn bracketed_paste(&self) -> bool {
        self.modes.bracketed_paste
    }

    /// What the program asked to hear of the mouse.
    pub fn mouse(&self) -> Mouse {
        self.mouse
    }

    /// A number that differs whenever something was written or the size changed.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub(crate) fn changed(&mut self) {
        self.changes += 1;
    }

    /// Takes the answers to be written back to the program.
    pub(crate) fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    /// The row the cursor is in, or the last one, which there always is.
    fn row(&mut self, y: usize) -> Option<&mut Row> {
        self.rows.get_mut(y)
    }

    fn erased(&self) -> Cell {
        Cell::erased(self.cursor.style.paper)
    }

    /// Erases columns `from..to` of row `y`.
    fn erase(&mut self, y: usize, from: usize, to: usize) {
        let with = self.erased();
        let columns = self.columns;
        let Some(row) = self.row(y) else { return };
        if from == 0 && to >= columns {
            row.clear(with.style.paper);
        } else {
            row.fill(from, to, with);
        }
    }

    /// Scrolls the region up. When it is the whole main screen, what leaves it goes into the
    /// history.
    fn scroll_up(&mut self, count: usize) {
        if self.top > 0 || self.bottom + 1 < self.rows.len() || self.is_alternate() {
            return self.shift(self.top, count, Toward::Top);
        }
        let paper = self.cursor.style.paper;
        let count = count.min(self.rows.len());
        for _ in 0..count {
            let Some(mut row) = self.rows.pop_front() else {
                break;
            };
            self.history.push(&row);
            row.clear(paper);
            self.rows.push_back(row);
        }
        self.stay_scrolled(count);
    }

    /// A view that is scrolled back stays on the rows it shows.
    fn stay_scrolled(&mut self, count: usize) {
        if self.scrolled > 0 {
            self.scrolled = (self.scrolled + count).min(self.history.len());
        }
    }

    /// Moves the rows from `top` to the end of the region, and blank ones come in.
    fn shift(&mut self, top: usize, count: usize, toward: Toward) {
        let paper = self.cursor.style.paper;
        let Some(region) = self.rows.make_contiguous().get_mut(top..=self.bottom) else {
            return;
        };
        let count = count.min(region.len());
        let kept = region.len() - count;
        let blank = match toward {
            Toward::Top => {
                region.rotate_left(count);
                region.get_mut(kept..)
            }
            Toward::Bottom => {
                region.rotate_right(count);
                region.get_mut(..count)
            }
        };
        for row in blank.unwrap_or_default() {
            row.clear(paper);
        }
    }

    fn newline(&mut self) {
        if self.cursor.y == self.bottom {
            self.scroll_up(1);
        } else if self.cursor.y + 1 < self.rows.len() {
            self.cursor.y += 1;
        }
    }

    /// Puts the cursor in a column of the row it is in.
    fn go_to_column(&mut self, x: usize) {
        self.cursor.x = x.min(self.columns - 1);
        self.wrap_next = false;
    }

    /// Puts the cursor at a place a program counts from the top, or from the region's.
    fn go_to(&mut self, x: usize, y: usize) {
        let (first, last) = if self.modes.origin {
            (self.top, self.bottom)
        } else {
            (0, self.rows.len() - 1)
        };
        self.cursor.y = (first + y).min(last);
        self.go_to_column(x);
    }

    /// Moves the cursor up, not out of the region it is in.
    fn go_up(&mut self, count: usize) {
        let first = if self.cursor.y >= self.top {
            self.top
        } else {
            0
        };
        self.cursor.y = self.cursor.y.saturating_sub(count).max(first);
        self.wrap_next = false;
    }

    /// Moves the cursor down, not out of the region it is in.
    fn go_down(&mut self, count: usize) {
        let last = if self.cursor.y <= self.bottom {
            self.bottom
        } else {
            self.rows.len() - 1
        };
        self.cursor.y = (self.cursor.y + count).min(last);
        self.wrap_next = false;
    }

    /// Back to the cursor that was saved.
    fn restore_cursor(&mut self) {
        self.cursor = self.saved;
        self.keep_cursor_inside();
    }

    fn keep_cursor_inside(&mut self) {
        let (last_column, last_row) = (self.columns - 1, self.rows.len() - 1);
        for cursor in [&mut self.cursor, &mut self.saved] {
            cursor.x = cursor.x.min(last_column);
            cursor.y = cursor.y.min(last_row);
        }
        self.wrap_next = false;
    }

    /// Shows the alternate screen, blank, or goes back to the main one and its cursor.
    fn show_alternate(&mut self, on: bool) {
        if on == self.is_alternate() {
            return;
        }
        if on {
            let blank = self.rows.iter().map(|_| Row::new(self.columns)).collect();
            let rows = std::mem::replace(&mut self.rows, blank);
            self.behind = Some(Behind {
                rows,
                cursor: self.cursor,
            });
            self.scrolled = 0;
        } else if let Some(behind) = self.behind.take() {
            (self.rows, self.cursor) = (behind.rows, behind.cursor);
            self.keep_cursor_inside();
        }
    }

    /// Everything as it was at the start, but for the history and what is counted.
    fn reset(&mut self) {
        self.show_alternate(false);
        let fresh = Self::new(self.size());
        let old = std::mem::replace(self, fresh);
        self.history = old.history;
        self.changes = old.changes;
        self.prompts = old.prompts;
        self.replies = old.replies;
        self.drawn = old.drawn;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toward {
    Top,
    Bottom,
}
