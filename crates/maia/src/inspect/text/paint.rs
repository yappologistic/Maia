//! What a line looks like besides its letters: its colours, its ground and what was found in it.

use std::cell::LazyCell;
use std::ops::Range;

use maia_base::text::Needle;
use maia_text::diff::Kind as Change;
use maia_text::environment::{Environment, Kind as Secret};
use maia_text::lines::ShownBytes;
use maia_text::preview;
use maia_theme::Colors;
use rune::{Color, ColorSpan, TextHighlight};

use super::level::{self, Level};
use super::{Shaped, Text};

/// The hits that are shown in one line of a file too large to be searched as a whole.
const MOST_HITS: usize = 200;

/// The part of a line that one row shows.
pub(super) struct Piece<'a> {
    /// The line, counted from 0.
    pub line: usize,
    /// The line as it is written.
    pub real: &'a str,
    /// The byte of the text it begins at.
    pub offset: usize,
    /// The line as it is shown.
    pub shown: &'a str,
    /// The bytes of that which are in the row.
    pub part: Range<usize>,
}

impl Piece<'_> {
    /// How much of these bytes of the shown line is in the row, counted from its start.
    fn cut(&self, bytes: Range<usize>) -> Option<Range<usize>> {
        let from = bytes.start.max(self.part.start);
        let to = bytes.end.min(self.part.end);
        (from < to).then(|| from - self.part.start..to - self.part.start)
    }

    /// Where in the row places of the text are, which come in their order.
    fn places<T>(
        &self,
        found: impl Iterator<Item = (Range<usize>, T)>,
    ) -> impl Iterator<Item = (Range<usize>, T)> {
        let mut bytes = ShownBytes::new(self.real);
        found
            .map_while(move |(place, what)| {
                let from = bytes.at(place.start.saturating_sub(self.offset));
                (from < self.part.end)
                    .then(|| (from..bytes.at(place.end.saturating_sub(self.offset)), what))
            })
            .filter_map(|(place, what)| Some((self.cut(place)?, what)))
    }

    /// The bytes of the text that the whole line has.
    fn bytes(&self) -> Range<usize> {
        self.offset..self.offset + self.real.len()
    }
}

/// How a row is painted.
pub(super) struct Paint {
    pub ink: Color,
    pub ground: Option<Color>,
    /// Parts in another colour.
    pub spans: Vec<ColorSpan>,
}

impl Paint {
    fn new(ink: Color) -> Self {
        Self {
            ink,
            ground: None,
            spans: Vec::new(),
        }
    }

    fn on(self, ground: Color) -> Self {
        let ground = Some(ground);
        Self { ground, ..self }
    }

    fn span(&mut self, part: Range<usize>, color: Color) {
        let span = ColorSpan::new(part.start as u32, part.end as u32, color);
        self.spans.push(span);
    }
}

impl Text {
    /// How `piece` is painted, by what the text is.
    pub(super) fn paint(&self, c: &Colors, piece: &Piece<'_>) -> Paint {
        match &self.shaped {
            Shaped::Secrets(secrets) => secret(secrets, c, piece),
            Shaped::Changes(diff) => change(diff.kind(piece.line), c),
            Shaped::Nothing if self.kind == preview::Kind::Log => said(c, piece),
            Shaped::Nothing => {
                let mut paint = Paint::new(c.ink);
                for (part, color) in piece.places(self.colours.within(piece.bytes(), &c.code)) {
                    paint.span(part, color);
                }
                paint
            }
        }
    }

    /// What was found in `piece`, tinted.
    pub(super) fn hits(&self, c: &Colors, piece: &Piece<'_>) -> Vec<TextHighlight> {
        let Some(hunt) = &self.hunt else {
            return Vec::new();
        };
        if let Some(finder) = hunt.finder() {
            let found = piece.places(finder.within(piece.bytes()));
            let [here, other] = [true, false].map(|is| LazyCell::new(move || c.under_found(is)));
            return found
                .map(|(part, is)| {
                    let ink = if is { *here } else { *other };
                    tint(c, part, is, ink)
                })
                .collect();
        }
        let Some(needle) = Needle::typed(hunt.query()) else {
            return Vec::new();
        };
        let is_current = hunt.line() == Some(piece.line as u64);
        let mut found = needle
            .find_all(piece.shown.as_bytes())
            .take(MOST_HITS)
            .peekable();
        if found.peek().is_none() {
            return Vec::new();
        }
        let ink = c.under_found(is_current);
        found
            .map(|at| tint(c, at..at + needle.len(), is_current, ink))
            .collect()
    }
}

/// A line of a file of settings, whose values are hidden.
fn secret(secrets: &Environment, c: &Colors, piece: &Piece<'_>) -> Paint {
    match secrets.kind(piece.line) {
        Secret::Open => Paint::new(c.code.comment),
        Secret::Hidden => Paint::new(c.quiet),
        Secret::Pair { key_end, .. } => {
            let is_shown = secrets.is_shown(piece.line);
            let mut paint = Paint::new(if is_shown { c.ink } else { c.quiet });
            paint.span(0..key_end, c.code.property);
            paint
        }
    }
}

/// A line of a list of changes.
fn change(kind: Change, c: &Colors) -> Paint {
    match kind {
        Change::Head | Change::Remark => Paint::new(c.quiet),
        Change::Hunk => Paint::new(c.accent_text).on(c.accent.alpha(0.07)),
        Change::Same => Paint::new(c.ink),
        Change::Added => Paint::new(c.ink).on(c.good.alpha(0.14)),
        Change::Removed => Paint::new(c.ink).on(c.danger.alpha(0.12)),
    }
}

/// A line of a log.
fn said(c: &Colors, piece: &Piece<'_>) -> Paint {
    let said = level::of(piece.shown);
    let mut paint = Paint::new(match said.level {
        Level::Bad => c.danger,
        Level::Warning => c.warn,
        Level::Usual => c.ink,
        Level::Detail => c.quiet,
    });
    if let Some(time) = piece.cut(0..said.time) {
        paint.span(time, c.quiet);
    }
    paint
}

/// `part` with `under`, the colour under what was found, which takes too long to be asked for with
/// each of hundreds in a line.
fn tint(c: &Colors, part: Range<usize>, is_current: bool, under: Color) -> TextHighlight {
    let mut hit = TextHighlight::new(part, under);
    hit.pad = 0.0;
    hit.radius = 2.0;
    hit.vpad = 0.0;
    if is_current {
        hit.ring = Some((c.warn, 1.0));
    }
    hit
}
