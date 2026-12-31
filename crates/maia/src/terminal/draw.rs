//! The screen of a shell as rows of text. A row is drawn anew only when something in it changed;
//! one that scrolled is the same row in another place.

use std::sync::Arc;

use maia_config::Settings;
use maia_term::{
    Colour, CursorShape, Line, Looks, Paint, Palette, Rgb, Size, Span as Cells, Style,
};
use maia_theme::{contrast, readable};
use maia_ui::style;
use rune::{Color, El, Family, ImePurpose, Span, TextDecoration, TextStyle, memo, rich};

use super::{Terminal, signs};
use crate::app::App;
use crate::inspect::paper::code_family;

/// How high a line is for each point of the size of the font. It is not higher than that, so that
/// frames made of characters are closed.
const HIGH: f32 = 1.32;

/// The room round the text.
pub const PAD: [f32; 2] = [12.0, 8.0];

/// The font of the terminal: that of code, as it is set.
pub fn font(settings: &Settings) -> TextStyle {
    let size = settings.inspector_font_size.clamp(8.0, 32.0);
    TextStyle {
        size,
        ..style::CODE.lh((size * HIGH).floor())
    }
    .family(code_family(settings))
}

/// How large a cell is with `font`, whose letters are all as wide.
pub fn cell(font: TextStyle) -> [f32; 2] {
    // Many at once, as one alone is rounded.
    let wide = rune::text::measure("0000000000000000", &[], font, None).0 / 16.0;
    [wide.max(1.0), font.line_height]
}

/// The cells that fit into `room`.
pub fn fits(room: [f32; 2], cell: [f32; 2]) -> Size {
    let count = |far: f32, one: f32, least: f32| (far / one).floor().clamp(least, 1000.0) as u16;
    Size {
        columns: count(room[0] - PAD[0] * 2.0, cell[0], 2.0),
        rows: count(room[1] - PAD[1], cell[1], 1.0),
    }
}

/// Lines with a number for each that stays while the line does, so that it can be told whether
/// one was drawn before.
#[derive(Default)]
pub struct Numbered {
    lines: Vec<(Arc<Line>, u64)>,
    last: u64,
}

impl Numbered {
    /// Takes `lines` for those on screen. The ones before are still held while they are looked
    /// for, so a new line is never taken for one of them.
    pub fn take(&mut self, lines: &[Arc<Line>]) {
        let before = std::mem::take(&mut self.lines);
        self.lines.reserve(lines.len());
        for (at, line) in lines.iter().enumerate() {
            let same = |(known, _): &&(Arc<Line>, u64)| Arc::ptr_eq(known, line);
            let known = before
                .get(at)
                .filter(same)
                .or_else(|| before.iter().find(same))
                .map(|(_, number)| *number);
            let number = known.unwrap_or_else(|| {
                self.last += 1;
                self.last
            });
            self.lines.push((Arc::clone(line), number));
        }
    }
}

fn rgb(color: Color) -> Rgb {
    let written = color.hex();
    let packed = written
        .get(1..7)
        .and_then(|it| u32::from_str_radix(it, 16).ok());
    let [_, red, green, blue] = packed.unwrap_or_default().to_be_bytes();
    [red, green, blue]
}

fn color([red, green, blue]: Rgb) -> Color {
    Color::srgb_u8(red, green, blue)
}

/// Whether a letter is a piece of a picture, whose colours are meant as they are: blocks, and the
/// shapes that lead from one ground to the next in a prompt.
fn is_drawing(letter: char) -> bool {
    matches!(letter, '\u{2580}'..='\u{259f}' | '\u{e0b0}'..='\u{e0d7}')
}

/// The sixteen colours programs know by number, from the theme's.
fn palette(c: &maia_theme::Colors) -> Palette {
    let black = if c.dark {
        c.sheet.mix(c.ink, 0.22)
    } else {
        c.ink
    };
    let dull = [
        black,
        c.danger,
        c.good,
        c.warn,
        c.accent_text,
        c.code.keyword,
        c.code.kind,
        c.quiet,
    ];
    let first = std::array::from_fn(|at| match (at, dull.get(at % 8)) {
        (8, _) => rgb(c.code.comment),
        (15, _) | (_, None) => rgb(c.ink),
        (0..8, Some(own)) => rgb(*own),
        // The bright ones are a step nearer to the text.
        (_, Some(own)) => rgb(own.mix(c.ink, 0.3)),
    });
    Palette {
        ink: rgb(c.ink),
        paper: rgb(c.sheet),
        first,
    }
}

/// Columns of a row that something is said about.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Mark {
    Selected,
    Found,
    Current,
    Link,
}

/// What rows are drawn with.
struct Brush {
    palette: Palette,
    colors: maia_theme::Colors,
    font: TextStyle,
    /// The font for pictures that prompts print.
    signs: Option<Family>,
    cell: [f32; 2],
}

impl Brush {
    fn new(app: &App) -> Self {
        let font = font(&app.settings);
        Self {
            palette: palette(&app.look.colors),
            colors: app.look.colors,
            font,
            signs: app.terminal.signs.family,
            cell: cell(font),
        }
    }

    /// Something at a column.
    fn at(&self, column: usize, columns: usize) -> El {
        let (left, wide) = (column as f32 * self.cell[0], columns as f32 * self.cell[0]);
        rune::el()
            .pin(Some(left), Some(0.0), None, None)
            .size(wide, self.cell[1])
    }

    fn mark(&self, kind: Mark, from: usize, to: usize) -> El {
        let c = &self.colors;
        let place = self.at(from, to + 1 - from);
        match kind {
            Mark::Selected => place.fill(c.accent.alpha(if c.dark { 0.38 } else { 0.24 })),
            Mark::Found => place.fill(c.warn.alpha(0.3)).radius(2.0),
            Mark::Current => place
                .fill(c.warn.alpha(0.55))
                .radius(2.0)
                .border(1.0, c.warn),
            Mark::Link => place.child(
                rune::el()
                    .pin(Some(0.0), None, Some(0.0), Some(1.0))
                    .h(1.0)
                    .fill(c.accent_text),
            ),
        }
    }

    /// The colour of `text`, as far from what is behind it as it takes to be read. Programs do not
    /// know the theme: the colours they ask for are for a black or a white terminal.
    fn ink(&self, style: Style, text: &str) -> Color {
        let Paint { ink, paper } = self.palette.paint(style);
        let (ink, paper) = (color(ink), paper.map_or(self.colors.sheet, color));
        if style.looks.has(Looks::HIDDEN) || text.chars().any(is_drawing) {
            return ink;
        }
        // Text that asked for no colour loses nothing by another.
        let least = match style.ink {
            _ if style.looks.has(Looks::DIM) => 2.0,
            Colour::Default => 4.5,
            // The words of a prompt, on a ground of their own: a grey that is meant to be black.
            _ if style.paper != Colour::Default => 4.5,
            _ => 3.0,
        };
        let on_dark = contrast(paper, Color::WHITE) > contrast(paper, Color::BLACK);
        readable(ink, &[paper], least, on_dark)
    }

    /// `letters`, of which the first says what they are, in the middle of `place`, their cells.
    fn letters(&self, place: El, letters: String, bold: bool, ink: Color) -> El {
        let first = letters.chars().next();
        if let Some(shape) = first.and_then(|it| signs::shape(it, self.cell, ink)) {
            return place.shape(shape);
        }
        let mut font = self.font;
        if bold {
            font.weight = 700.0;
        }
        if let Some(family) = self.signs.filter(|_| first.is_some_and(signs::needs_font)) {
            font = font.family(family);
        }
        place
            .center()
            .child(rune::text(letters).font(font).nowrap().color(ink))
    }

    fn row(&self, line: &Line, marks: &[(Mark, usize, usize)]) -> El {
        let mut row = rune::el().w_full().h(self.cell[1]);
        for span in &line.spans {
            if let Some(paper) = self.palette.paint(span.style).paper {
                let from = usize::from(span.columns.start);
                let ground = self.at(from, usize::from(span.columns.end) - from);
                row = row.child(ground.fill(color(paper)));
            }
        }
        row = row.children(
            marks
                .iter()
                .map(|(kind, from, to)| self.mark(*kind, *from, *to)),
        );
        if !line.text.trim_end().is_empty() {
            row = row.child(self.text(line));
        }
        row.children(line.pinned.iter().map(|own| {
            let letters: String = std::iter::once(own.character)
                .chain(own.marks.iter().copied())
                .collect();
            let bold = own.style.looks.has(Looks::BOLD);
            let ink = self.ink(own.style, &letters);
            let place = self.at(own.column.into(), own.columns.into());
            self.letters(place, letters, bold, ink)
        }))
    }

    fn text(&self, line: &Line) -> El {
        let spans = line.spans.iter().map(|span| {
            let looks = span.style.looks;
            let text = line.text.get(span.bytes.clone()).unwrap_or_default();
            let ink = self.ink(span.style, text);
            let mut own = Span::new(span.bytes.start, span.bytes.end).color(ink);
            if looks.has(Looks::BOLD) {
                own = own.weight(700.0);
            }
            if looks.has(Looks::ITALIC) {
                own = own.italic();
            }
            own
        });
        let lines = line.spans.iter().flat_map(|span| {
            let has = |look| span.style.looks.has(look).then(|| span.bytes.clone());
            has(Looks::UNDERLINE)
                .map(TextDecoration::underline)
                .into_iter()
                .chain(has(Looks::STRIKE).map(TextDecoration::strikethrough))
        });
        rich(line.text.as_str(), spans.collect::<Vec<_>>())
            .font(self.font)
            // Arrows and the like stay the characters that were printed.
            .font_features([(*b"calt", 0)])
            .color(self.colors.ink)
            .nowrap()
            .text_decorations(lines.collect::<Vec<_>>())
            .pin(Some(0.0), Some(0.0), None, None)
    }
}

/// The columns of the row `number` that something is said about, those below first.
fn marks(terminal: &Terminal, number: u64, columns: usize) -> Vec<(Mark, usize, usize)> {
    let on_row = |kind: Mark, cells: Cells| {
        let (from, to) = cells.columns(number)?;
        let to = to.min(columns.saturating_sub(1));
        (from <= to).then_some((kind, from, to))
    };
    let shell = terminal.shells.front();
    let selected = shell.and_then(maia_term::Shell::selection);
    let search = shell.and_then(|shell| shell.search.as_ref());
    let found = search.into_iter().flat_map(|search| {
        search
            .on_rows(number, number + 1)
            .filter_map(|(cells, current)| {
                on_row(if current { Mark::Current } else { Mark::Found }, cells)
            })
    });
    let link = terminal.link.as_ref().map(|(cells, _)| *cells);
    found
        .chain(selected.and_then(|cells| on_row(Mark::Selected, cells)))
        .chain(link.and_then(|cells| on_row(Mark::Link, cells)))
        .collect()
}

/// The rows on screen and the cursor.
pub fn rows(app: &App) -> Vec<El> {
    let terminal = &app.terminal;
    let Some(view) = &terminal.view else {
        return Vec::new();
    };
    let brush = Brush::new(app);
    let c = &brush.colors;
    let ground = (
        c.ink,
        c.sheet,
        c.accent,
        c.code.keyword,
        brush.font.size.to_bits(),
        brush.cell.map(f32::to_bits),
        (brush.font.family, brush.signs),
    );
    let mut rows = Vec::with_capacity(view.lines.len() + 1);
    let numbered = &terminal.numbered.lines;
    let top = |row: usize| row as f32 * brush.cell[1];
    for (at, (line, number)) in numbered.iter().enumerate() {
        let lasting = view.first + at as u64;
        let marks = marks(terminal, lasting, view.size.columns.into());
        if marks.is_empty() && line.text.is_empty() {
            continue;
        }
        let drawn = memo(
            format!("terminal/row/{lasting}"),
            (number, &marks, ground),
            || brush.row(line, &marks),
        );
        rows.push(
            rune::el()
                .key(format!("terminal/line/{lasting}"))
                .pin(Some(0.0), Some(top(at)), Some(0.0), None)
                .h(brush.cell[1])
                .child(drawn),
        );
    }
    if let Some(cursor) = view.cursor {
        let row = usize::from(cursor.row);
        let column = usize::from(cursor.column);
        let line = view.lines.get(row).map(|line| &**line);
        let mark = cursor_mark(terminal, &brush, line, cursor.shape, column);
        let lasting = rune::el()
            .key("terminal/cursor")
            .pin(Some(0.0), Some(top(row)), Some(0.0), None)
            .h(brush.cell[1]);
        rows.push(lasting.child(mark));
        if !terminal.composing.is_empty() {
            rows.push(composing(terminal, &brush, top(row), column));
        }
    }
    rows
}

/// The character at a column and how many columns it takes.
fn letter(line: Option<&Line>, column: usize) -> (Option<char>, usize) {
    let Some(line) = line else { return (None, 1) };
    let own = line
        .pinned
        .iter()
        .find(|own| usize::from(own.column) == column);
    match own {
        Some(own) => (Some(own.character), own.columns.into()),
        None => (line.text.chars().nth(column).filter(|it| *it != ' '), 1),
    }
}

fn cursor_mark(
    terminal: &Terminal,
    brush: &Brush,
    line: Option<&Line>,
    shape: CursorShape,
    column: usize,
) -> El {
    let c = &brush.colors;
    let (under, columns) = letter(line, column);
    let place = brush.at(column, columns).key("terminal/caret");
    if !terminal.has_keys {
        return place.radius(1.0).border(1.0, c.quiet);
    }
    let place = place.ime_cursor().ime_purpose(ImePurpose::Terminal);
    if !terminal.lit {
        return place;
    }
    match shape {
        CursorShape::Block => {
            let place = place.fill(c.accent).radius(1.0);
            match under {
                Some(it) => brush.letters(place, it.to_string(), false, c.on_accent),
                None => place,
            }
        }
        CursorShape::Bar => place.child(
            rune::el()
                .fill(c.accent)
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w(2.0),
        ),
        CursorShape::Underline => place.child(
            rune::el()
                .fill(c.accent)
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(2.0),
        ),
    }
}

/// What an input method is putting together, over what is at the cursor.
fn composing(terminal: &Terminal, brush: &Brush, top: f32, column: usize) -> El {
    let c = &brush.colors;
    let text = terminal.composing.clone();
    let all = 0..text.len();
    let left = column as f32 * brush.cell[0];
    rune::row()
        .key("terminal/composing")
        .pin(Some(left), Some(top), None, None)
        .h(brush.cell[1])
        .fill(c.raised)
        .child(
            rune::text(text)
                .font(brush.font)
                .nowrap()
                .color(c.ink)
                .text_decoration(TextDecoration::underline(all)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_holds_whole_cells() {
        let one = [6.0, 13.0];
        let size = fits([504.0, 73.0], one);
        assert_eq!((size.columns, size.rows), (80, 5));
        let none = fits([0.0, 0.0], one);
        assert_eq!((none.columns, none.rows), (2, 1), "never none");
    }

    #[test]
    fn what_programs_colour_can_be_read_in_every_theme() {
        for theme in &maia_theme::THEMES {
            let colors = theme.colors();
            let brush = Brush {
                palette: palette(&colors),
                colors,
                font: style::CODE,
                signs: None,
                cell: [8.0, 17.0],
            };
            let numbers = || (0..=u8::MAX).map(Colour::Palette);
            for own in numbers().chain([Colour::Default]) {
                let on = |ink, paper, looks| Style { ink, paper, looks };
                let none = Looks::default();
                for style in [
                    on(own, Colour::Default, none),
                    on(Colour::Default, own, none),
                    on(Colour::Palette(7), own, none),
                ] {
                    let ground = brush.palette.paint(style).paper;
                    let ground = ground.map_or(colors.sheet, color);
                    let seen = contrast(brush.ink(style, "a"), ground);
                    let is_plain = style.ink == Colour::Default;
                    let least = if is_plain || style.paper != Colour::Default {
                        4.5
                    } else {
                        3.0
                    };
                    assert!(seen >= least, "{}: {style:?} has {seen}", theme.id);
                }
                let picture = on(own, Colour::Default, none);
                let meant = color(brush.palette.paint(picture).ink);
                assert_eq!(brush.ink(picture, "\u{2580}"), meant);
            }
        }
    }

    #[test]
    fn a_line_keeps_its_number_where_it_scrolls_to() {
        let line = |text: &str| {
            Arc::new(Line {
                text: text.to_owned(),
                ..Line::default()
            })
        };
        let [a, b, c] = ["a", "b", "c"].map(line);
        let mut numbered = Numbered::default();
        numbered.take(&[Arc::clone(&a), Arc::clone(&b)]);
        let first: Vec<u64> = numbered.lines.iter().map(|it| it.1).collect();
        numbered.take(&[b, c, line("a")]);
        let then: Vec<u64> = numbered.lines.iter().map(|it| it.1).collect();
        assert_eq!(then[0], first[1]);
        assert!(!first.contains(&then[1]) && !first.contains(&then[2]));
    }
}
