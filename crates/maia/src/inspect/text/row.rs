//! How the lines of a text are drawn, and which part of which line a row is.

use std::rc::Rc;
use std::sync::Arc;

use maia_base::text::{Needle, columns_of};
use maia_text::diff::Kind as Change;
use maia_text::environment::Kind as Secret;
use maia_text::lines::{ShownBytes, shown};
use maia_text::preview;
use maia_text::wrap::Rows;
use maia_ui::icons;
use rune::{Align, Color, ColorSpan, El, ScrollPos, TextHighlight};

use super::blame::Who;
use super::level::{self, Level};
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
    /// The rows of long lines, with the text and the width they are for.
    rows: Option<(u64, usize, usize, Arc<Rows>)>,
    is_wrapped: bool,
    /// Lines found in a large file, and whether that is all of them.
    pub counted: (u64, bool),
    /// A line in sight was not read yet.
    pub is_waiting: bool,
}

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
        let (_, _, _, rows) = self.rows.as_ref().filter(|_| self.is_wrapped)?;
        Some(rows)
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

/// How much of `range` is in the row from `start` with `length` bytes.
fn within(range: (usize, usize), start: usize, length: usize) -> Option<(usize, usize)> {
    let from = range.0.saturating_sub(start);
    let to = range.1.saturating_sub(start).min(length);
    (from < to).then_some((from, to))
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
        let digits = |count: usize| count.max(100).ilog10() as f32 + 1.0;
        let numbers = if !app.inspect.options.numbers {
            0.0
        } else if let Shaped::Changes(_) = self.shaped {
            digits(count) * 2.0 * letters.wide + 34.0
        } else if let Some(first) = self.first {
            digits(count + first) * letters.wide + 24.0
        } else {
            0.0
        };
        laid.blame = self.blame_width(app, letters.wide, wide);
        laid.gutter = (numbers + laid.blame).max(if laid.blame > 0.0 { 0.0 } else { EDGE });
        laid.letters = Some(letters);
        laid.is_wrapped = self.wraps(app) && self.filter.is_empty();
        let columns = letters.columns(wide - laid.gutter - AFTER);
        if laid.is_wrapped
            && let Some(lines) = self.lines()
        {
            let wanted = (self.version, lines.text().len(), columns);
            if laid
                .rows
                .as_ref()
                .is_none_or(|(version, length, width, _)| (*version, *length, *width) != wanted)
            {
                let rows = Arc::new(Rows::new(lines, columns));
                laid.rows = Some((self.version, lines.text().len(), columns, rows));
            }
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
        if let Source::Large(file) = &self.source {
            let pos = self.at.get();
            let first = (f64::from(pos.offset[1]) / f64::from(letters.high)) as u64;
            let many = (high / letters.high) as u64 + 2;
            file.want_lines(first.saturating_sub(many)..first + 2 * many);
        }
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

    fn moved(&self, pos: ScrollPos) {
        self.at.set(pos);
        if let Source::Large(file) = &self.source {
            let high = f64::from(self.laid.borrow().letters.map_or(18.0, |it| it.high));
            let first = (f64::from(pos.offset[1]) / high) as u64;
            let many = (f64::from(pos.viewport[1]) / high) as u64 + 2;
            file.want_lines(first.saturating_sub(many)..first + 2 * many);
        }
    }

    /// One row: what stands before the line, and the line or the part of it that fits.
    fn row(&self, app: &App, id: Id, row: usize) -> Option<El> {
        let mut laid = self.laid.borrow_mut();
        let letters = laid.letters(app);
        let cut = laid.cut(self, row)?;
        let c = &app.look.colors;
        let line = cut.line;
        // The line as it is, where it begins in the text, and what of it is not hidden.
        let large;
        let (real, offset) = match &self.source {
            Source::Whole(log) => (log.lines().line(line), log.lines().range(line).start),
            Source::Large(file) => {
                let read = file.line(line as u64);
                laid.is_waiting |= read.is_none();
                large = read.unwrap_or_default();
                (large.as_str(), 0)
            }
        };
        if self.lines().is_none() {
            let wide = columns_of(&shown(real)).max(FIRST_GUESS);
            self.longest.set(self.longest.get().max(wide));
        }
        let whole = match &self.shaped {
            Shaped::Secrets(secrets) => secrets.row(self.lines()?, line),
            _ => shown(real),
        };
        let part = whole.get(cut.start..cut.end.unwrap_or(whole.len()))?;
        let mut spans: Vec<ColorSpan> = Vec::new();
        let mut ink = c.ink;
        let mut ground = None;
        match &self.shaped {
            Shaped::Secrets(secrets) => match secrets.kind(line) {
                Secret::Open => ink = c.code.comment,
                Secret::Hidden => ink = c.quiet,
                Secret::Pair { key_end, .. } => {
                    spans.push(ColorSpan::new(0, key_end as u32, c.code.property));
                    if !secrets.is_shown(line) {
                        ink = c.quiet;
                    }
                }
            },
            Shaped::Changes(diff) => match diff.kind(line) {
                Change::Head | Change::Remark => ink = c.quiet,
                Change::Hunk => {
                    ink = c.accent_text;
                    ground = Some(c.accent.alpha(0.07));
                }
                Change::Same => {}
                Change::Added => ground = Some(c.good.alpha(0.14)),
                Change::Removed => ground = Some(c.danger.alpha(0.12)),
            },
            Shaped::Nothing if self.kind == preview::Kind::Log => {
                let log = level::of(&whole);
                ink = match log.level {
                    Level::Bad => c.danger,
                    Level::Warning => c.warn,
                    Level::Usual => c.ink,
                    Level::Detail => c.quiet,
                };
                if let Some((from, to)) = within((0, log.time), cut.start, part.len()) {
                    spans.push(ColorSpan::new(from as u32, to as u32, c.quiet));
                }
            }
            Shaped::Nothing => {
                let bytes = offset..offset + real.len();
                let mut places = ShownBytes::new(real);
                for (bytes, color) in self.colours.within(bytes, &c.code) {
                    let from = places.at(bytes.start - offset);
                    if from >= cut.start + part.len() {
                        break;
                    }
                    let to = places.at(bytes.end - offset);
                    if let Some((from, to)) = within((from, to), cut.start, part.len()) {
                        spans.push(ColorSpan::new(from as u32, to as u32, color));
                    }
                }
            }
        }
        let hits = self.hits(app, real, &whole, line, offset, &cut, part.len());
        let mut words = rune::text(part.to_owned())
            .key("t")
            .font(letters.font)
            .color(ink)
            .nowrap()
            .selectable(true)
            .text_highlights(hits);
        if !spans.is_empty() {
            words = words.color_spans_shared(Rc::from(spans));
        }
        let before = self.before(app, id, &laid, &letters, &cut);
        let row = rune::row()
            .h(letters.high)
            .w_full()
            .items_center()
            .child(before)
            .child(words)
            .children(self.lock(app, id, line));
        Some(match ground {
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

    /// What was found in a row, tinted.
    #[expect(clippy::too_many_arguments, reason = "each is a part of one row")]
    fn hits(
        &self,
        app: &App,
        real: &str,
        whole: &str,
        line: usize,
        offset: usize,
        cut: &Cut,
        length: usize,
    ) -> Vec<TextHighlight> {
        let Some(hunt) = &self.hunt else {
            return Vec::new();
        };
        let c = &app.look.colors;
        let tint = |from: usize, to: usize, is_current: bool| {
            let color = c.warn.alpha(if is_current { 0.55 } else { 0.24 });
            let mut hit = TextHighlight::new(from..to, color);
            hit.pad = 0.0;
            hit.radius = 2.0;
            hit.vpad = 0.0;
            if is_current {
                hit.ring = Some((c.warn, 1.0));
            }
            hit
        };
        let mut hits = Vec::new();
        if let Some(finder) = hunt.finder() {
            let mut places = ShownBytes::new(real);
            for (bytes, is_current) in finder.within(offset..offset + real.len()) {
                let from = places.at(bytes.start.saturating_sub(offset));
                if from >= cut.start + length {
                    break;
                }
                let to = places.at(bytes.end - offset);
                if let Some((from, to)) = within((from, to), cut.start, length) {
                    hits.push(tint(from, to, is_current));
                }
            }
        } else if let Some(needle) = Needle::typed(hunt.query()) {
            let is_current = hunt.line() == Some(line as u64);
            let found = needle.find_all(whole.as_bytes()).take(200);
            hits.extend(found.map(|at| tint(at, at + needle.len(), is_current)));
        }
        hits
    }
}
