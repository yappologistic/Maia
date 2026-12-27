//! Rows as the interface draws them, made once and handed out again while they are the same.

use std::ops::Range;
use std::sync::Arc;

use crate::cell::{Looks, Style};
use crate::row::{Edge, Row};

/// A row ready to be drawn. The same `Arc` comes back in the next view when nothing in the row
/// changed, so what was shaped for it can be used again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// Its characters up to the last one there is to see, one for each column: a space stands
    /// for every column of a pinned one.
    pub text: String,
    /// The parts of it that are not in the plain style, left to right, none over another.
    pub spans: Vec<Span>,
    /// Characters to be drawn at their own column, as a font may give them another width.
    pub pinned: Vec<Pinned>,
    /// Hyperlinks a program made.
    pub links: Vec<Hyperlink>,
    /// The text goes on in the next row.
    pub runs_on: bool,
    /// The last column was left empty, as the wide character that comes next did not fit.
    pub short: bool,
}

/// A part of a line in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// The columns it takes.
    pub columns: Range<u16>,
    /// Its bytes in the line's text.
    pub bytes: Range<usize>,
    /// How it is drawn.
    pub style: Style,
}

/// A character that is placed by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    /// Its first column.
    pub column: u16,
    /// One or two.
    pub columns: u16,
    /// The character.
    pub character: char,
    /// Combining marks drawn with it.
    pub marks: Vec<char>,
    /// How it is drawn.
    pub style: Style,
}

/// Columns that are a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink {
    /// The columns it takes.
    pub columns: Range<u16>,
    /// Where it leads, as the program wrote it: not checked in any way.
    pub address: Arc<str>,
}

impl Line {
    pub(crate) fn of(row: &Row) -> Self {
        let mut line = Self {
            runs_on: row.edge.runs_on(),
            short: row.edge == Edge::RunsOnShort,
            ..Self::default()
        };
        let cells = row.trimmed();
        line.text.reserve(cells.len());
        if row.is_plain() {
            line.text.extend(cells.iter().map(|cell| cell.character));
            return line;
        }
        for (at, cell) in cells.iter().enumerate() {
            let column = at as u16;
            let from = line.text.len();
            let looks = cell.style.looks;
            let style = cell.style.chosen();
            if looks.has(Looks::WIDE.with(Looks::MARKED)) || !is_common(cell.character) {
                line.text.push(' ');
                line.pinned.push(Pinned {
                    column,
                    columns: if looks.has(Looks::WIDE) { 2 } else { 1 },
                    character: cell.character,
                    marks: row.marks(at).collect(),
                    style,
                });
            } else {
                line.text.push(cell.character);
            }
            if style != Style::PLAIN {
                line.add_span(column, from, style);
            }
        }
        for link in row.links() {
            line.add_link(row, link.from..link.to, &link.address);
        }
        line.links.sort_by_key(|link| link.columns.start);
        line
    }

    fn add_span(&mut self, column: u16, from: usize, style: Style) {
        let to = self.text.len();
        match self.spans.last_mut() {
            Some(last) if last.columns.end == column && last.style == style => {
                last.columns.end = column + 1;
                last.bytes.end = to;
            }
            _ => self.spans.push(Span {
                columns: column..column + 1,
                bytes: from..to,
                style,
            }),
        }
    }

    /// Adds the columns of a link that still are one: others may have been written over.
    fn add_link(&mut self, row: &Row, columns: Range<u16>, address: &Arc<str>) {
        let mut from = None;
        for column in columns.start..=columns.end {
            let linked =
                column < columns.end && row.cell(column.into()).style.looks.has(Looks::LINKED);
            match (from, linked) {
                (None, true) => from = Some(column),
                (Some(start), false) => {
                    self.links.push(Hyperlink {
                        columns: start..column,
                        address: Arc::clone(address),
                    });
                    from = None;
                }
                _ => {}
            }
        }
    }
}

/// Whether the terminal's font has this character, in the width of the others: what people write
/// and the lines, blocks and shades that programs draw frames and bars with. The ranges are those
/// of the font Maia comes with.
fn is_common(character: char) -> bool {
    matches!(character,
        ' '..='~'
        | '\u{a0}'..='\u{ac}'
        | '\u{ae}'..='\u{131}'
        | '\u{134}'..='\u{17f}'
        | '\u{388}'..='\u{38a}'
        | '\u{38e}'..='\u{3a1}'
        | '\u{3a3}'..='\u{3cf}'
        | '\u{401}'..='\u{40c}'
        | '\u{40e}'..='\u{44f}'
        | '\u{451}'..='\u{45c}'
        | '\u{2013}'..='\u{2014}'
        | '\u{2018}'..='\u{2022}'
        | '\u{2026}'
        | '\u{2190}'..='\u{2199}'
        | '\u{2500}'..='\u{25a1}')
}

/// Which row a line was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// This version of a row on the screen.
    Screen(u64),
    /// The row with this number in the history, which does not change until its width does.
    History(u64),
}

/// The lines given out last.
#[derive(Debug, Default)]
pub(crate) struct Drawn {
    lines: Vec<(Source, Arc<Line>)>,
    /// How many changed rows were given a stamp.
    stamps: u64,
}

impl Drawn {
    /// Forgets the lines of the history, whose numbers now mean other rows.
    pub(crate) fn renumbered(&mut self) {
        self.lines.clear();
    }

    /// The lines of a view: `count` rows of the history from number `first` on, then rows of
    /// the screen. Only those that were not in the last view are made.
    pub(crate) fn view<'a>(
        &mut self,
        (first, count): (u64, usize),
        read: impl Fn(u64) -> Row,
        screen: impl Iterator<Item = &'a mut Row>,
    ) -> Vec<Arc<Line>> {
        let before = std::mem::take(&mut self.lines);
        let mut lines = Vec::with_capacity(before.len());
        for number in first..first + count as u64 {
            let source = Source::History(number);
            let line = seen(&before, lines.len(), source)
                .unwrap_or_else(|| Arc::new(Line::of(&read(number))));
            lines.push((source, line));
        }
        for row in screen {
            if row.stamp == 0 {
                self.stamps += 1;
                row.stamp = self.stamps;
            }
            let source = Source::Screen(row.stamp);
            let line =
                seen(&before, lines.len(), source).unwrap_or_else(|| Arc::new(Line::of(row)));
            lines.push((source, line));
        }
        self.lines = lines;
        self.lines
            .iter()
            .map(|(_, line)| Arc::clone(line))
            .collect()
    }
}

/// The line made before from the same source: likely the one at the same place, or else one
/// that scrolled.
fn seen(before: &[(Source, Arc<Line>)], index: usize, source: Source) -> Option<Arc<Line>> {
    let same = |(from, _): &&(Source, Arc<Line>)| *from == source;
    before
        .get(index)
        .filter(same)
        .or_else(|| before.iter().find(same))
        .map(|(_, line)| Arc::clone(line))
}
