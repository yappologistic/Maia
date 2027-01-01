//! How the rows of a change are drawn.

use maia_base::say;
use maia_git::diff::{Diff, Hunk, Line, LineKind};
use maia_ui::{Look, line, style};
use rune::{Color, El, SurfaceFit, TextStyle, WheelEvent};

use super::{Laid, Row, Shot};
use crate::app::App;
use crate::git::code;

/// The height of a line of code that is not wrapped.
pub const HIGH: f32 = 20.0;
/// The height of a hunk's heading.
const HEADING: f32 = 30.0;
/// The width of a letter in the font of code, and of one in its line numbers.
pub const LETTER: f32 = 7.52;
pub const DIGIT: f32 = 6.62;
/// The font of line numbers.
const NUMBER: TextStyle = TextStyle {
    size: 11.0,
    ..style::CODE
};

/// How rows are drawn, the same for all of a change.
pub struct Draw<'a> {
    pub look: &'a Look,
    pub diff: &'a Diff,
    pub laid: &'a Laid,
    /// How far the lines are moved to the left.
    pub across: f32,
    /// Whether long lines go on below.
    pub wraps: bool,
    /// Makes what it likes of the cell of a line, by its place in the change.
    pub dress: &'a dyn Fn(usize, El) -> El,
    /// What stands at the end of a hunk's heading.
    pub end: &'a dyn Fn(usize) -> Option<El>,
}

/// The line a hunk begins at, in the file as it is now where it is still there.
fn line_of(hunk: &Hunk) -> u32 {
    if hunk.new_start > 0 {
        hunk.new_start
    } else {
        hunk.old_start
    }
}

impl Draw<'_> {
    /// The row at `at`.
    pub fn row(&self, at: usize) -> El {
        match self.laid.rows.get(at) {
            Some(Row::Hunk(hunk)) => self.heading(*hunk),
            Some(Row::Line(line)) => self.cell(Some(*line), None),
            Some(Row::Pair(old, new)) => {
                let half = |line, is_new| {
                    let cell = self.cell(line, Some(is_new));
                    rune::row().w_frac(0.5).min_w(0.0).child(cell)
                };
                rune::row()
                    .w_full()
                    .child(half(*old, false))
                    .child(half(*new, true))
            }
            None => self.cut(),
        }
    }

    /// How much of the lines does not fit into `width` points.
    pub fn beyond(laid: &Laid, width: f32) -> f32 {
        let digits = laid.digits as f32 * DIGIT;
        let (width, gutter) = if laid.is_side {
            (width / 2.0, digits + 34.0)
        } else {
            (width, 2.0 * digits + 42.0)
        };
        (laid.widest as f32 * LETTER + gutter + 16.0 - width).max(0.0)
    }

    fn heading(&self, hunk: usize) -> El {
        let c = &self.look.colors;
        let hunk_of = self.diff.hunks().get(hunk);
        let (at, words) = hunk_of.map_or((0, ""), |hunk| (line_of(hunk), hunk.heading.as_str()));
        rune::row()
            .w_full()
            .h(HEADING)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .fill(c.stripe)
            .child(
                rune::text(format!("Line {at}"))
                    .font(style::META)
                    .color(c.quiet)
                    .nowrap(),
            )
            .child(
                line(words.to_owned(), style::CODE, c.quiet)
                    .shrink()
                    .min_w(0.0),
            )
            .child(rune::el().grow(1.0))
            .children((self.end)(hunk))
    }

    /// One line, or the place of one that the other side does not have. `side` is `None` in one
    /// column, else whether it is the new one.
    fn cell(&self, at: Option<usize>, side: Option<bool>) -> El {
        let c = &self.look.colors;
        let found = at.and_then(|at| Some((at, self.diff.lines().get(at)?)));
        let row = rune::row().w_full().min_h(HIGH);
        let Some((at, of)) = found else {
            return row.fill(c.stripe.alpha(c.stripe.a * 0.6));
        };
        let (ground, mark, sign) = self.colors(of.kind);
        let numbers = self.numbers(of, side);
        let sign = rune::text(sign)
            .font(style::CODE.lh(HIGH))
            .color(mark)
            .w(16.0)
            .nowrap();
        let row = row
            .fill(ground)
            .pl(12.0)
            .children(numbers)
            .child(sign)
            .child(self.code(at, of.kind));
        (self.dress)(at, row)
    }

    fn colors(&self, kind: LineKind) -> (Color, Color, &'static str) {
        let c = &self.look.colors;
        let ground = if c.dark { 0.14 } else { 0.10 };
        match kind {
            LineKind::Same => (c.sheet.alpha(0.0), c.quiet, ""),
            LineKind::Removed => (
                c.danger.alpha(ground),
                self.look.on_own(c.danger, ground),
                "\u{2212}",
            ),
            LineKind::Added => (c.good.alpha(ground), self.look.on_own(c.good, ground), "+"),
        }
    }

    fn numbers(&self, of: &Line, side: Option<bool>) -> Vec<El> {
        let of_line = |at: u32| {
            let words = if at == 0 {
                String::new()
            } else {
                at.to_string()
            };
            number(self.look, words, self.laid.digits).mr(8.0)
        };
        let old = if of.kind == LineKind::Added {
            0
        } else {
            of.old
        };
        let new = if of.kind == LineKind::Removed {
            0
        } else {
            of.new
        };
        match side {
            None => vec![of_line(old), of_line(new)],
            Some(false) => vec![of_line(old)],
            Some(true) => vec![of_line(new)],
        }
    }

    fn code(&self, at: usize, kind: LineKind) -> El {
        let c = &self.look.colors;
        let marked = self.diff.changed(at);
        let mark = match kind {
            LineKind::Removed => c.danger,
            _ => c.good,
        };
        let mark = mark.alpha(if c.dark { 0.34 } else { 0.24 });
        let tints = self.laid.tints.get(at).map_or(&[][..], Vec::as_slice);
        let spans = code::spans(self.look, tints, &marked, mark);
        let words = rune::rich(self.diff.text(at).into_owned(), spans)
            .font(style::CODE.lh(HIGH))
            .color(c.ink);
        shifted(words, self.across, self.wraps)
    }

    /// The last row of a change that was not read to its end.
    fn cut(&self) -> El {
        note(self.look, "The rest is not shown: this change is very long")
    }
}

/// The number of a line, as wide as one of so many `digits`.
pub fn number(look: &Look, words: String, digits: usize) -> El {
    rune::text(words)
        .font(NUMBER.lh(HIGH))
        .color(look.colors.quiet)
        .align(rune::Align::End)
        .w((digits as f32 * DIGIT).ceil())
        .nowrap()
        .a11y_hidden()
}

/// How far the wheel moves long lines sideways, if that is where it goes: Shift turns it too.
pub fn across(app: &App, wheel: WheelEvent) -> Option<f32> {
    let wheel = app.wheel_way(wheel);
    let by = if wheel.mods.shift {
        -wheel.dy
    } else {
        -wheel.dx
    };
    (wheel.mods.shift || by.abs() > wheel.dy.abs()).then_some(by)
}

/// A line of code that takes the rest of its row: moved to the left by `across` and cut off, or
/// going on below.
pub fn shifted(words: El, across: f32, wraps: bool) -> El {
    let place = rune::el().grow(1.0).min_w(0.0).min_h(HIGH);
    if wraps {
        return place.pr(12.0).child(words.wrap_anywhere());
    }
    let words = words.nowrap().pin(Some(-across), Some(0.0), None, None);
    place.h(HIGH).clip_soft(0.0).child(words)
}

/// A quiet line in place of a change.
pub fn note(look: &Look, words: &str) -> El {
    rune::row()
        .w_full()
        .min_h(44.0)
        .px(16.0)
        .py(8.0)
        .items_center()
        .child(maia_ui::words(words, style::TEXT, look.colors.quiet))
}

/// The two versions of a picture beside each other, or the one there is. Each is at most `most`
/// points high.
pub fn pictures(look: &Look, both: &[Option<Shot>; 2], most: f32) -> El {
    let [old, new] = both;
    let names = match (old.is_some(), new.is_some()) {
        (true, true) => ["Before", "After"],
        (true, false) => ["Deleted", ""],
        _ => ["", "Added"],
    };
    let shots = [old, new].into_iter().zip(names);
    let shown = shots.filter_map(|(shot, name)| Some(picture(look, shot.as_ref()?, name, most)));
    rune::row()
        .w_full()
        .padding(16.0)
        .gap(16.0)
        .items_start()
        .children(shown)
}

fn picture(look: &Look, shot: &Shot, name: &str, most: f32) -> El {
    let c = &look.colors;
    let [width, height] = shot.size;
    let high = (height as f32).clamp(48.0, most);
    let facts = format!(
        "{width} \u{d7} {height} \u{b7} {}",
        say::size(shot.bytes as u64)
    );
    rune::col()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .child(
            rune::el()
                .w_full()
                .h(high)
                .role("img")
                .label(name.to_owned())
                .pixels_fit(&shot.pixels, SurfaceFit::Fit),
        )
        .child(
            rune::row()
                .w_full()
                .gap(8.0)
                .justify_center()
                .child(line(name.to_owned(), style::LABEL, c.ink))
                .child(line(facts, style::META, c.quiet)),
        )
}
