//! How the lines of a text are drawn, and which part of which line a row is.

use std::rc::Rc;

use maia_base::text::columns_of;
use maia_text::environment::Kind as Secret;
use maia_text::lines::{Lines, ShownBytes, shown};
use maia_text::preview;
use maia_text::wrap::Rows;
use maia_ui::icons;
use rune::{Align, Color, El, ScrollPos};

use super::blame::Who;
use super::paint::Piece;
use super::{Shaped, Source, Text};
use crate::app::App;
use crate::inspect::facts::EDGE;
use crate::inspect::paper::{Letters, Paper};
use crate::inspect::show::Place;
use crate::panels::Id;

/// Room after the end of a line.
const AFTER: f32 = 20.0;
/// The least that a button in a line can be hit at.
const TARGET: f32 = 24.0;
/// The columns of a file whose longest line is not known yet.
const FIRST_GUESS: usize = 120;

/// How the lines were laid out when they were drawn last.
#[derive(Default)]
pub(super) struct Laid {
    letters: Option<Letters>,
    /// The width of the numbers and what else stands before the lines.
    pub gutter: f32,
    /// The width of what is said about who wrote each line.
    pub blame: f32,
    /// The rows of long lines, and what they are for.
    rows: Option<(For, Rows)>,
    is_wrapped: bool,
    /// Lines found in a large file, and whether that is all of them.
    pub counted: (u64, bool),
    /// A line in sight was not read yet.
    pub is_waiting: bool,
}

/// The version of a text, its length and the columns that its lines are broken at.
type For = (u64, usize, usize);

/// The part of a line in one row.
pub(super) struct Cut {
    /// The line, counted from 0.
    pub line: usize,
    /// The bytes of its shown form where the row begins and ends.
    pub start: usize,
    end: Option<usize>,
}

impl Laid {
    /// The letters they were drawn with.
    pub fn letters(&self, app: &App) -> Letters {
        self.letters.unwrap_or_else(|| Letters::of(app))
    }

    /// Whether long lines go on below.
    pub fn is_wrapped(&self) -> bool {
        self.is_wrapped
    }

    fn wrapped(&self) -> Option<&Rows> {
        let (_, rows) = self.rows.as_ref().filter(|_| self.is_wrapped)?;
        Some(rows)
    }

    /// Breaks the lines anew, when they are others or there is another width for them.
    fn wrap(&mut self, version: u64, lines: &Lines, columns: usize) {
        let wanted = (version, lines.text().len(), columns);
        if self.rows.as_ref().is_none_or(|(now, _)| *now != wanted) {
            self.rows = Some((wanted, Rows::new(lines, columns)));
        }
    }

    /// What is in `row`.
    pub fn cut(&self, text: &Text, row: usize) -> Option<Cut> {
        if let Some(rows) = self.wrapped() {
            let (line, start, end) = rows.at(row)?;
            return Some(Cut { line, start, end });
        }
        let line = if text.filter.is_empty() {
            row
        } else {
            text.filter.line(row)?
        };
        Some(Cut {
            line,
            start: 0,
            end: None,
        })
    }

    /// The row with byte `byte` of `line`.
    pub fn row_of(&self, text: &Text, line: usize, byte: usize) -> usize {
        if let (Some(rows), Some(lines)) = (self.wrapped(), text.lines()) {
            let at = ShownBytes::new(lines.line(line)).at(byte);
            return rows.row_of(line, at);
        }
        match text.filter.len() {
            Some(count) => (0..count)
                .find(|at| text.filter.line(*at).is_some_and(|at| at >= line))
                .unwrap_or(count),
            None => line,
        }
    }

    /// The column of byte `byte` of `line`, when it is not wrapped.
    pub fn column(text: &Text, line: usize, byte: usize) -> usize {
        let of = |line: &str| {
            let at = ShownBytes::new(line).at(byte);
            columns_of(shown(line).get(..at).unwrap_or_default())
        };
        match &text.source {
            Source::Whole(log) => of(log.lines().line(line)),
            Source::Large(file) => file.line(line as u64).map_or(0, |line| of(&line)),
        }
    }
}

impl Text {
    /// The lines in the room of `at`.
    pub(super) fn rows(&self, app: &App, at: Place) -> El {
        let mut letters = Letters::of(app);
        if matches!(self.shaped, Shaped::Secrets(_)) {
            letters.high = letters.high.max(TARGET);
        }
        let [wide, high] = at.size;
        let count = match &self.source {
            Source::Whole(log) => log.lines().len(),
            Source::Large(file) => file.lines().0 as usize,
        };
        let mut laid = self.laid.borrow_mut();
        let numbers = self.numbers_width(app, count, letters.wide);
        laid.blame = self.blame_width(app, letters.wide, wide);
        laid.gutter = (numbers + laid.blame).max(if laid.blame > 0.0 { 0.0 } else { EDGE });
        laid.letters = Some(letters);
        laid.is_wrapped = self.wraps(app) && self.filter.is_empty();
        let columns = letters.columns(wide - laid.gutter - AFTER);
        if laid.is_wrapped
            && let Some(lines) = self.lines()
        {
            laid.wrap(self.version, lines, columns);
        }
        let rows = match (laid.wrapped(), self.filter.len()) {
            (Some(rows), _) => rows.len(),
            (None, Some(count)) => count,
            (None, None) => count,
        };
        let longest = match self.longest.get() {
            0 if self.lines().is_none() => FIRST_GUESS,
            longest => longest,
        };
        let across = if laid.is_wrapped {
            wide
        } else {
            laid.gutter + longest as f32 * letters.wide + AFTER
        };
        // Rows of another width are others, though there may be as many.
        let version = self.version * 100_000 + if laid.is_wrapped { columns as u64 } else { 0 };
        let id = at.panel;
        let paper = Paper {
            key: at.key("paper"),
            label: "Text",
            size: [wide, high],
            rows,
            high: letters.high,
            wide: across,
            pad: 8.0,
            head: None,
            version,
            at_end: self.kind == preview::Kind::Log,
        };
        drop(laid);
        self.want(self.at.get().offset[1], high, letters.high);
        let row = move |app: &App, row: usize| {
            let text = app.inspect.show(id).and_then(|show| show.as_a::<Self>());
            text.and_then(|text| text.row(app, id, row))
                .unwrap_or_else(rune::el)
        };
        let moved = move |app: &mut App, pos: ScrollPos| {
            if let Some(text) = app.inspect.show_as::<Self>(id) {
                text.moved(pos);
            }
        };
        paper
            .el(row, moved)
            .selection_group(true)
            .role("document")
            .fill(app.look.colors.sheet)
    }

    /// The room for the numbers of `count` lines, of which each digit is `digit` wide.
    fn numbers_width(&self, app: &App, count: usize, digit: f32) -> f32 {
        let digits = |count: usize| (count.max(100).ilog10() as f32 + 1.0) * digit;
        if !app.inspect.options.numbers {
            return 0.0;
        }
        match (&self.shaped, self.first) {
            (Shaped::Changes(_), _) => digits(count) * 2.0 + 34.0,
            (_, Some(first)) => digits(count + first) + 24.0,
            (_, None) => 0.0,
        }
    }

    fn moved(&self, pos: ScrollPos) {
        self.at.set(pos);
        let high = self.laid.borrow().letters.map_or(18.0, |it| it.high);
        self.want(pos.offset[1], pos.viewport[1], high);
    }

    /// Has a large file read the lines in a window `high` points high whose top is at `top`, and
    /// as many before and after it.
    fn want(&self, top: f32, high: f32, line: f32) {
        if let Source::Large(file) = &self.source {
            let first = (f64::from(top) / f64::from(line)) as u64;
            let many = (high / line) as u64 + 2;
            file.want_lines(first.saturating_sub(many)..first + 2 * many);
        }
    }

    /// One row: what stands before the line, and the line or the part of it that fits.
    fn row(&self, app: &App, id: Id, row: usize) -> Option<El> {
        let mut laid = self.laid.borrow_mut();
        let letters = laid.letters(app);
        let cut = laid.cut(self, row)?;
        let line = cut.line;
        let large;
        let (real, offset) = match &self.source {
            Source::Whole(log) => (log.lines().line(line), log.lines().range(line).start),
            Source::Large(file) => {
                let read = file.line(line as u64);
                laid.is_waiting |= read.is_none();
                large = read.unwrap_or_default();
                let wide = columns_of(&shown(&large)).max(FIRST_GUESS);
                self.longest.set(self.longest.get().max(wide));
                (large.as_str(), 0)
            }
        };
        let whole = match &self.shaped {
            Shaped::Secrets(secrets) => secrets.row(self.lines()?, line),
            _ => shown(real),
        };
        let piece = Piece {
            line,
            real,
            offset,
            shown: &whole,
            part: cut.start..cut.end.unwrap_or(whole.len()),
        };
        let part = whole.get(piece.part.clone())?.to_owned();
        let c = &app.look.colors;
        let paint = self.paint(c, &piece);
        let mut words = rune::text(part)
            .key("t")
            .font(letters.font)
            .color(paint.ink)
            .nowrap()
            .selectable(true)
            .text_highlights(self.hits(c, &piece));
        if !paint.spans.is_empty() {
            words = words.color_spans_shared(Rc::from(paint.spans));
        }
        let row = rune::row()
            .h(letters.high)
            .w_full()
            .items_center()
            .child(self.before(app, id, &laid, &letters, &cut))
            .child(words)
            .children(self.lock(app, id, line));
        Some(match paint.ground {
            Some(color) => row.fill(color),
            None => row,
        })
    }

    /// The button that shows a hidden value, at the end of its line.
    fn lock(&self, app: &App, id: Id, line: usize) -> Option<El> {
        let Shaped::Secrets(secrets) = &self.shaped else {
            return None;
        };
        if !matches!(secrets.kind(line), Secret::Pair { .. }) || secrets.shows_all {
            return None;
        }
        let is_shown = secrets.is_shown(line);
        let (icon, what) = if is_shown {
            (&icons::EYE_OFF, "Hide this value")
        } else {
            (&icons::EYE, "Show this value")
        };
        let button = maia_ui::IconButton::new(&app.look, format!("value/{line}"), icon, what)
            .size(TARGET)
            .on_press(move |app: &mut App| {
                let text = app.inspect.show_as::<Self>(id);
                if let Some(Shaped::Secrets(secrets)) = text.map(|text| &mut text.shaped) {
                    secrets.toggle(line);
                }
            });
        Some(button.el().ml(6.0))
    }

    /// The numbers and what else stands before a line. It stays while the lines go to the side.
    fn before(&self, app: &App, id: Id, laid: &Laid, letters: &Letters, cut: &Cut) -> El {
        let c = &app.look.colors;
        let font = letters.smaller(0.9);
        let number = |number: Option<String>, wide: f32, ink: Color| {
            rune::text(number.unwrap_or_default())
                .font(font)
                .color(ink)
                .align(Align::End)
                .nowrap()
                .w(wide)
        };
        let is_first = cut.start == 0;
        let room = laid.gutter - laid.blame;
        let all = rune::row()
            .key("g")
            .size(laid.gutter, letters.high)
            .items_center()
            .sticky_left(0.0)
            .fill(c.sheet)
            .a11y_hidden();
        let who = self
            .who
            .as_ref()
            .and_then(Who::found)
            .filter(|_| laid.blame > 0.0)
            .map(|blame| {
                super::blame::gutter(app, id, blame, cut.line, is_first, laid.blame, letters)
            });
        let blank =
            (laid.blame > 0.0 && who.is_none()).then(|| rune::el().size(laid.blame, letters.high));
        let all = all.children(who).children(blank);
        if !app.inspect.options.numbers || room < 20.0 {
            return all;
        }
        if let Shaped::Changes(diff) = &self.shaped {
            let (old, new) = diff.numbers(cut.line);
            let half = (room - 14.0) / 2.0;
            return all
                .child(number(old.map(|n| n.to_string()), half, c.faint))
                .child(number(new.map(|n| n.to_string()), half, c.faint));
        }
        let of = self
            .first
            .filter(|_| is_first)
            .map(|first| first + cut.line);
        all.child(number(of.map(|n| n.to_string()), room - 14.0, c.faint))
    }
}
