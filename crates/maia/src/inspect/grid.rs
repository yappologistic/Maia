//! Rows and columns: a table of a file or of a database, in which cells can be chosen.

use std::cell::Cell;
use std::sync::Arc;

use maia_base::say;
use maia_text::select::copied;
use maia_text::table::{By, Cells, Table, one_line};
use maia_ui::{line, style};
use rune::{Align, Drag, El, Key, KeyEvent, Phase, ScrollPos, Tx};

use super::paper::{Letters, Paper};
use super::show::{Place, Show};
use super::tree::reveal;
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// Room at both sides of a cell.
const PAD: f32 = 10.0;
/// More than the letters need above and below them.
const AIR: f32 = 6.0;

/// A table that is shown.
pub struct Grid {
    table: Arc<Table>,
    /// The width of each column in letters.
    widths: Vec<usize>,
    chosen: Option<Cells>,
    version: u64,
    at: Cell<ScrollPos>,
}

/// Where the columns are.
#[derive(Clone)]
struct Columns {
    letters: Letters,
    /// The width of the numbers of the rows.
    first: f32,
    /// Where each one ends, from the numbers on.
    ends: Arc<[f32]>,
}

impl Columns {
    fn wide(&self) -> f32 {
        self.first + self.ends.last().copied().unwrap_or(0.0)
    }

    fn high(&self) -> f32 {
        self.letters.high + AIR
    }

    /// How high the heads of the columns are, which are pressed.
    fn head_high(&self) -> f32 {
        self.high().max(24.0)
    }

    /// The column at a point from the start of the row, or the nearest.
    fn at(&self, x: f32) -> usize {
        let before = |end: &f32| *end <= x - self.first;
        let last = self.ends.len().saturating_sub(1);
        self.ends.partition_point(before).min(last)
    }

    /// Where a column begins and how wide it is.
    fn place(&self, column: usize) -> (f32, f32) {
        let end = self.ends.get(column).copied().unwrap_or(0.0);
        let start = column
            .checked_sub(1)
            .and_then(|before| self.ends.get(before))
            .copied()
            .unwrap_or(0.0);
        (start, end - start)
    }

    /// Those between two points from the first column on.
    fn within(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let first = self.ends.partition_point(|end| *end < from);
        let last = self.ends.partition_point(|end| *end < to);
        first..(last + 1).min(self.ends.len())
    }
}

impl Grid {
    /// A table, with no cell chosen.
    pub fn new(table: Arc<Table>, version: u64) -> Self {
        Self {
            widths: table.widths(),
            table,
            chosen: None,
            version,
            at: Cell::default(),
        }
    }

    /// Whether a cell is chosen.
    pub fn has_choice(&self) -> bool {
        self.chosen.is_some()
    }

    /// Chooses the first cell.
    pub fn begin(&mut self) {
        if self.table.rows() > 0 {
            self.choose((0, 0), By::Cells, false);
        }
    }

    fn columns(&self, app: &App) -> Columns {
        let letters = Letters::of(app);
        let digits = self.table.rows().max(10).ilog10() as f32 + 1.0;
        let mut end = 0.0;
        let ends = self.widths.iter().map(|width| {
            end += (*width as f32).mul_add(letters.wide, 2.0 * PAD).round();
            end
        });
        Columns {
            letters,
            first: (digits * letters.wide + 2.0 * PAD).round(),
            ends: ends.collect(),
        }
    }

    /// The table in the room of `at`.
    pub fn el(&self, app: &App, at: Place) -> El {
        let columns = self.columns(app);
        let id = at.panel;
        let head = self.head(app, id, &columns);
        let paper = Paper {
            key: at.key("grid"),
            label: "Table",
            size: at.size,
            rows: self.table.rows(),
            high: columns.high(),
            wide: columns.wide(),
            pad: 0.0,
            version: self.version,
            head: Some((head, columns.head_high() + 1.0)),
            at_end: false,
        };
        let row = move |app: &App, row: usize| {
            let grid = app.inspect.show(id).and_then(|show| show.as_a::<Self>());
            grid.map_or_else(rune::el, |grid| grid.row(app, id, row, &columns))
        };
        let moved = move |app: &mut App, pos: ScrollPos| {
            if let Some(grid) = app.inspect.show_as::<Self>(id) {
                grid.at.set(pos);
            }
        };
        paper.el(row, moved).role("table")
    }

    /// The columns that are in sight, and some at both sides.
    fn seen(&self, columns: &Columns) -> std::ops::Range<usize> {
        let at = self.at.get();
        let wide = at.viewport[0].max(1200.0);
        columns.within(at.offset[0] - wide, at.offset[0] + 2.0 * wide)
    }

    fn head(&self, app: &App, id: Id, columns: &Columns) -> El {
        let c = &app.look.colors;
        let font = columns.letters.font;
        let chosen = self.chosen.map(|cells| cells.corners());
        let cells = (0..columns.ends.len().min(512)).map(|column| {
            let (start, wide) = columns.place(column);
            let is_in =
                chosen.is_some_and(|((_, left), (_, right))| (left..=right).contains(&column));
            let title = self.table.heading(column).into_owned();
            rune::row()
                .key(format!("c{column}"))
                .pin(Some(columns.first + start), Some(0.0), None, None)
                .size(wide, columns.head_high())
                .px(PAD)
                .items_center()
                .fill(if is_in { c.selected } else { c.sheet })
                .role("columnheader")
                .label(title.clone())
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    let goes_on = tx.mods().shift;
                    app.choose_cells(id, (0, column), By::Columns, goes_on);
                })
                .child(
                    rune::text(title)
                        .font(rune::TextStyle {
                            weight: 600.0,
                            ..font
                        })
                        .color(c.ink)
                        .align(if self.table.is_numeric(column) {
                            Align::End
                        } else {
                            Align::Start
                        })
                        .truncate()
                        .w_full(),
                )
        });
        let corner = rune::el()
            .key("corner")
            .size(columns.first, columns.head_high())
            .fill(c.sheet)
            .sticky_left(0.0)
            .role("button")
            .label("Select all")
            .on_press(move |app: &mut App, _: &mut Tx| {
                if let Some(grid) = app.inspect.show_as::<Self>(id) {
                    grid.chosen = grid.table.all();
                }
            });
        rune::col()
            .fill(c.sheet)
            .child(
                rune::row()
                    .w_full()
                    .h(columns.head_high())
                    .children(cells)
                    .child(corner),
            )
            .child(maia_ui::hairline(&app.look))
    }

    fn row(&self, app: &App, id: Id, row: usize, columns: &Columns) -> El {
        let c = &app.look.colors;
        let letters = &columns.letters;
        let cells = self.seen(columns).map(|column| {
            let (start, wide) = columns.place(column);
            let text = self.table.cell(row, column);
            let is_in = self.chosen.is_some_and(|cells| cells.has(row, column));
            let shown = one_line(text).into_owned();
            let is_long = shown.len() > self.widths.get(column).copied().unwrap_or(0);
            let numeric = self.table.is_numeric(column);
            let cell = rune::row()
                .key(format!("c{column}"))
                .pin(Some(columns.first + start), Some(0.0), None, None)
                .size(wide, columns.high())
                .px(PAD)
                .items_center()
                .role("cell")
                .child(
                    rune::text(shown.clone())
                        .font(letters.font)
                        .color(c.ink)
                        .align(if numeric { Align::End } else { Align::Start })
                        .truncate()
                        .w_full(),
                );
            let cell = if is_in { cell.fill(c.selected) } else { cell };
            if is_long {
                let end = shown.floor_char_boundary(600);
                app.look
                    .told(cell, shown.get(..end).unwrap_or_default(), &[])
            } else {
                cell
            }
        });
        let is_row = self.chosen.is_some_and(|cells| {
            let ((top, _), (bottom, _)) = cells.corners();
            (top..=bottom).contains(&row)
        });
        let number = rune::row()
            .key("n")
            .size(columns.first, columns.high())
            .px(PAD)
            .items_center()
            .sticky_left(0.0)
            .fill(if is_row { c.selected } else { c.sheet })
            .child(
                rune::text((row + 1).to_string())
                    .font(letters.smaller(0.9))
                    .color(c.faint)
                    .align(Align::End)
                    .w_full(),
            );
        let place = columns.clone();
        rune::row()
            .key("cells")
            .w_full()
            .h(columns.high())
            .role("row")
            .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
                app.drag_cells(id, row, drag, &place, tx.mods().shift);
            })
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.cells_menu(id, tx))
            .children(cells)
            .child(number)
    }

    fn copy(&self, app: &mut App, tx: &mut Tx) -> bool {
        let Some(cells) = &self.chosen else {
            return false;
        };
        let text = self.table.selected(cells);
        app.notices.say(copied(&text));
        tx.copy(text);
        true
    }

    /// A key while the table has the keyboard.
    pub fn press(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.ctrl {
            return match &event.key {
                Key::Text(letter) if letter == "c" => self.copy(app, tx),
                Key::Text(letter) if letter == "a" => {
                    self.chosen = self.table.all();
                    true
                }
                _ => false,
            };
        }
        let last = (
            self.table.rows().saturating_sub(1),
            self.table.columns().saturating_sub(1),
        );
        let columns = self.columns(app);
        let now = self.at.get();
        let page = ((now.viewport[1] / columns.high()) as usize).saturating_sub(2);
        let Some(cells) = self.chosen else {
            let is_move = matches!(
                event.key,
                Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End
            );
            if is_move && self.table.rows() > 0 {
                let row = (now.offset[1] / columns.high()) as usize;
                self.choose((row.min(last.0), 0), By::Cells, false);
            }
            if event.key == Key::Escape {
                app.inspect.focus = None;
            }
            return is_move || event.key == Key::Escape;
        };
        let (row, column) = cells.head;
        let (row, column) = match &event.key {
            Key::Up => (row.saturating_sub(1), column),
            Key::Down => ((row + 1).min(last.0), column),
            Key::Left => (row, column.saturating_sub(1)),
            Key::Right => (row, (column + 1).min(last.1)),
            Key::PageUp => (row.saturating_sub(page.max(1)), column),
            Key::PageDown => ((row + page.max(1)).min(last.0), column),
            Key::Home => (0, column),
            Key::End => (last.0, column),
            Key::Escape => {
                self.chosen = None;
                return true;
            }
            _ => return false,
        };
        self.choose((row, column), By::Cells, event.mods.shift);
        let key = app.key_in_show(at, "grid");
        // The titles cover what is right below the top.
        reveal(&key, row, columns.high(), now, tx);
        let (start, wide) = columns.place(column);
        let (left, right) = (start, columns.first + start + wide);
        if left < now.offset[0] {
            tx.scroll_to_x(key, left);
        } else if right > now.offset[0] + now.viewport[0] {
            tx.scroll_to_x(key, right - now.viewport[0]);
        }
        true
    }

    fn choose(&mut self, head: (usize, usize), by: By, goes_on: bool) {
        let last = (
            self.table.rows().saturating_sub(1),
            self.table.columns().saturating_sub(1),
        );
        let anchor = self
            .chosen
            .filter(|_| goes_on)
            .map_or(head, |cells| cells.anchor);
        // Whole rows and columns go from edge to edge.
        let (anchor, head) = match by {
            By::Rows => ((anchor.0, 0), (head.0, last.1)),
            By::Columns => ((0, anchor.1), (last.0, head.1)),
            By::Cells | By::All => (anchor, head),
        };
        self.chosen = Some(Cells { anchor, head, by });
    }

    /// What is chosen, or how much there is.
    pub fn words(&self) -> String {
        let (rows, columns) = (self.table.rows(), self.table.columns());
        let (rows, columns) = if let Some(cells) = self.chosen {
            let ((top, left), (bottom, right)) = cells.corners();
            if (top, left) == (bottom, right) {
                return self.table.heading(left).into_owned();
            }
            (bottom - top + 1, right - left + 1)
        } else {
            if let Some(note) = self.table.note() {
                return note;
            }
            (rows, columns)
        };
        format!(
            "{} × {}",
            say::count(rows, "row", "rows"),
            say::count(columns, "column", "columns")
        )
    }
}

impl Show for Grid {
    fn view(&self, app: &App, at: Place) -> El {
        self.el(app, at)
    }

    fn bar(&self, app: &App, _: Place) -> Vec<El> {
        let words = line(self.words(), style::META, app.look.colors.quiet);
        vec![words.grow(1.0).min_w(0.0).shrink()]
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Lines) {
        super::text::text_sizes(app, lines);
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        self.press(app, at, event, tx)
    }
}

impl App {
    fn choose_cells(&mut self, id: Id, head: (usize, usize), by: By, goes_on: bool) {
        if let Some(grid) = self.inspect.show_as::<Grid>(id) {
            grid.choose(head, by, goes_on);
        }
    }

    /// A drag that began in `row` chooses the cells from there to the pointer.
    fn drag_cells(
        &mut self,
        id: Id,
        row: usize,
        drag: &mut Drag,
        columns: &Columns,
        goes_on: bool,
    ) {
        let Some(grid) = self.inspect.show_as::<Grid>(id) else {
            return;
        };
        let last = grid.table.rows().saturating_sub(1);
        let down = (drag.y / columns.high()).floor() as isize;
        let at = row.saturating_add_signed(down).min(last);
        let is_number = |x: f32| x - grid.at.get().offset[0] < columns.first;
        match drag.phase {
            Phase::Down => {
                let by = if is_number(drag.x) {
                    By::Rows
                } else {
                    By::Cells
                };
                grid.choose((row, columns.at(drag.x)), by, goes_on);
            }
            Phase::Move if !drag.cancelled() => {
                let by = grid.chosen.map_or(By::Cells, |cells| cells.by);
                grid.choose((at, columns.at(drag.x)), by, true);
            }
            Phase::Move | Phase::Up => {}
        }
    }

    fn cells_menu(&mut self, id: Id, tx: &mut Tx) {
        let mut lines = Lines::new();
        let item = maia_ui::Item::act("Copy").signed(Some(&maia_ui::icons::COPY));
        lines.line(item, move |app, tx| {
            app.with_show(id, |show, app| {
                if let Some(grid) = show.as_a::<Grid>() {
                    grid.copy(app, tx);
                }
            });
        });
        lines.line(maia_ui::Item::act("Select All"), move |app, _| {
            if let Some(grid) = app.inspect.show_as::<Grid>(id) {
                grid.chosen = grid.table.all();
            }
        });
        self.open_menu(lines, None, tx);
    }
}
