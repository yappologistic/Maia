//! Where the items of a list lie: lines from the top, each a group's heading or as many items as
//! fit beside each other.
//!
//! Everything that asks where something is goes through here: what is drawn, what a key moves to
//! and what a rubber band touches.

use std::ops::Range;

use maia_fs::view::View;

/// A line of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The heading of the group with this number.
    Head(usize),
    /// The items at these places.
    Items(Range<usize>),
}

/// The sizes a list is laid out with, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// How wide an item is with the room between it and the next.
    pub wide: f32,
    /// How high it is.
    pub high: f32,
    /// How high a heading is.
    pub head: f32,
    /// How high the first one is, with nothing above it to be told from.
    pub first: f32,
    /// How many are beside each other.
    pub across: usize,
}

struct Run {
    line: usize,
    top: f64,
    places: Range<usize>,
    head: Option<usize>,
}

/// A list laid out.
pub struct Flow {
    sizes: Sizes,
    runs: Vec<Run>,
    lines: usize,
    high: f64,
}

impl Flow {
    /// Lays out `view`.
    pub fn new(view: &View, sizes: Sizes) -> Self {
        let sizes = Sizes {
            across: sizes.across.max(1),
            ..sizes
        };
        let mut flow = Self {
            sizes,
            runs: Vec::with_capacity(view.groups.len().max(1)),
            lines: 0,
            high: 0.0,
        };
        if view.groups.is_empty() {
            flow.push(None, 0..view.items.len());
        }
        for (at, group) in view.groups.iter().enumerate() {
            let end = view
                .groups
                .get(at + 1)
                .map_or(view.items.len(), |next| next.first);
            flow.push(Some(at), group.first..end);
        }
        flow
    }

    fn push(&mut self, head: Option<usize>, places: Range<usize>) {
        let rows = places.len().div_ceil(self.sizes.across);
        self.runs.push(Run {
            line: self.lines,
            top: self.high,
            places,
            head,
        });
        self.lines += rows + usize::from(head.is_some());
        self.high += rows as f64 * f64::from(self.sizes.high);
        self.high += self.high_of(head);
    }

    /// How high the heading of the group with this number is.
    fn high_of(&self, head: Option<usize>) -> f64 {
        head.map_or(0.0, |at| {
            f64::from(if at == 0 {
                self.sizes.first
            } else {
                self.sizes.head
            })
        })
    }

    /// How many lines there are.
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// How high all of them are.
    pub fn height(&self) -> f64 {
        self.high
    }

    /// What is on `line`.
    pub fn line(&self, line: usize) -> Option<Line> {
        let run = self
            .runs
            .partition_point(|run| run.line <= line)
            .checked_sub(1)?;
        let run = self.runs.get(run)?;
        let mut below = line - run.line;
        if let Some(head) = run.head {
            if below == 0 {
                return Some(Line::Head(head));
            }
            below -= 1;
        }
        let first = run.places.start + below * self.sizes.across;
        (first < run.places.end)
            .then(|| Line::Items(first..(first + self.sizes.across).min(run.places.end)))
    }

    /// The places of the items on `lines`.
    pub fn places(&self, lines: Range<usize>) -> Range<usize> {
        let mut items = lines.filter_map(|line| match self.line(line)? {
            Line::Items(places) => Some(places),
            Line::Head(_) => None,
        });
        let Some(first) = items.next() else {
            return 0..0;
        };
        let end = items.next_back().map_or(first.end, |last| last.end);
        first.start..end
    }

    /// How high `line` is.
    pub fn line_height(&self, line: usize) -> f32 {
        match self.line(line) {
            Some(Line::Head(0)) => self.sizes.first,
            Some(Line::Head(_)) => self.sizes.head,
            _ => self.sizes.high,
        }
    }

    fn run_of(&self, place: usize) -> Option<&Run> {
        self.runs
            .iter()
            .rev()
            .find(|run| run.places.contains(&place))
    }

    fn head_of(&self, run: &Run) -> f64 {
        self.high_of(run.head)
    }

    /// Where the item at `place` begins and ends from the top.
    pub fn span(&self, place: usize) -> Option<[f64; 2]> {
        let run = self.run_of(place)?;
        let row = (place - run.places.start) / self.sizes.across;
        let top = run.top + self.head_of(run) + row as f64 * f64::from(self.sizes.high);
        Some([top, top + f64::from(self.sizes.high)])
    }

    /// Where the item at `place` begins: from the top, and from the left.
    pub fn corner(&self, place: usize) -> Option<(f64, f32)> {
        let [top, _] = self.span(place)?;
        let column = (place - self.run_of(place)?.places.start) % self.sizes.across;
        Some((top, column as f32 * self.sizes.wide))
    }

    /// The place of the item nearest to the point `down` from the top and `across` from the left.
    pub fn nearest(&self, down: f64, across: f32) -> Option<usize> {
        let full = |run: &&Run| !run.places.is_empty();
        let above = self.runs.partition_point(|run| run.top <= down);
        let above = self.runs.iter().take(above).rev().find(full);
        let run = above.or_else(|| self.runs.iter().find(full))?;
        let from = run.top + self.head_of(run);
        let [row, column] = [
            (down - from) / f64::from(self.sizes.high),
            f64::from(across / self.sizes.wide.max(1.0)),
        ]
        .map(|at| at.floor().max(0.0) as usize);
        let rows = run.places.len().div_ceil(self.sizes.across);
        let line = run.places.start + row.min(rows.saturating_sub(1)) * self.sizes.across;
        Some((line + column.min(self.sizes.across - 1)).min(run.places.end - 1))
    }

    /// Where the keyboard comes to from `place` by `rows` lines of items, in the same column.
    pub fn vertically(&self, place: usize, rows: isize) -> usize {
        let across = self.sizes.across;
        let Some(mut at) = self.runs.iter().position(|run| run.places.contains(&place)) else {
            return place;
        };
        let start = |at: usize| self.runs.get(at).map_or(0, |run| run.places.start);
        let column = (place - start(at)) % across;
        let mut row = ((place - start(at)) / across).cast_signed() + rows;
        loop {
            let Some(run) = self.runs.get(at) else {
                return place;
            };
            let count = run.places.len().div_ceil(across).cast_signed();
            if row < 0 {
                let above = self
                    .runs
                    .iter()
                    .take(at)
                    .rposition(|run| !run.places.is_empty());
                let Some(above) = above else {
                    return run.places.start + column.min(run.places.len() - 1);
                };
                at = above;
                let rows = self
                    .runs
                    .get(at)
                    .map_or(0, |run| run.places.len().div_ceil(across));
                row += rows.cast_signed();
            } else if row >= count {
                let below = self
                    .runs
                    .iter()
                    .skip(at + 1)
                    .position(|run| !run.places.is_empty());
                let Some(below) = below else {
                    let last = (count - 1).max(0).cast_unsigned() * across + column;
                    return run.places.start + last.min(run.places.len() - 1);
                };
                row -= count;
                at += 1 + below;
            } else {
                let there = row.cast_unsigned() * across + column;
                return run.places.start + there.min(run.places.len() - 1);
            }
        }
    }

    /// The places of what a band from `left` to `right` and from `top` to `bottom` touches, as
    /// runs in order.
    pub fn touched(&self, [left, right]: [f32; 2], [top, bottom]: [f64; 2]) -> Vec<Range<usize>> {
        let wide = self.sizes.wide.max(1.0);
        let column = |x: f32| (x / wide).floor().max(0.0) as usize;
        let columns = column(left)..(column(right) + 1).min(self.sizes.across);
        let mut found = Vec::new();
        if columns.is_empty() || right < 0.0 {
            return found;
        }
        let first = self
            .runs
            .partition_point(|run| run.top <= top)
            .saturating_sub(1);
        for run in self.runs.iter().skip(first) {
            if run.top > bottom {
                break;
            }
            let from = run.top + self.head_of(run);
            let row = |y: f64| ((y - from) / f64::from(self.sizes.high)).floor().max(0.0) as usize;
            if bottom < from {
                continue;
            }
            let end = (row(bottom) + 1).min(run.places.len().div_ceil(self.sizes.across));
            for row in row(top)..end {
                let line = run.places.start + row * self.sizes.across;
                let places = line + columns.start..(line + columns.end).min(run.places.end);
                if !places.is_empty() {
                    found.push(places);
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_fs::view::Group;

    fn sizes(across: usize) -> Sizes {
        Sizes {
            wide: 100.0,
            high: 50.0,
            head: 20.0,
            first: 20.0,
            across,
        }
    }

    fn plain(count: u32) -> View {
        let mut view = View::default();
        view.items.extend(0..count);
        view
    }

    /// Five items, a folded group, and two items.
    fn grouped() -> View {
        let group = |first, count, closed, row| Group {
            label: String::new(),
            count,
            closed,
            row,
            first,
        };
        let mut view = plain(7);
        view.groups = vec![
            group(0, 5, false, 0),
            group(5, 9, true, 6),
            group(5, 2, false, 7),
        ];
        view
    }

    #[test]
    fn a_lower_first_heading_moves_all_that_comes_after_it() {
        let lower = Sizes {
            first: 5.0,
            ..sizes(3)
        };
        let (flow, usual) = (
            Flow::new(&grouped(), lower),
            Flow::new(&grouped(), sizes(3)),
        );
        // The first item of the line of each.
        for (place, first) in [0, 0, 0, 3, 3, 5, 5].into_iter().enumerate() {
            let [[top, _], [then, _]] = [&flow, &usual].map(|flow| flow.span(place).unwrap());
            assert_eq!(then - top, 15.0, "{place}");
            assert_eq!(flow.nearest(top + 1.0, 0.0), Some(first));
        }
        let summed: f32 = (0..flow.lines()).map(|line| flow.line_height(line)).sum();
        assert_eq!(f64::from(summed), flow.height());
    }

    #[test]
    fn lines_hold_a_heading_or_items() {
        let flow = Flow::new(&grouped(), sizes(3));
        let lines: Vec<_> = (0..flow.lines())
            .map(|line| flow.line(line).unwrap())
            .collect();
        assert_eq!(
            lines,
            [
                Line::Head(0),
                Line::Items(0..3),
                Line::Items(3..5),
                Line::Head(1),
                Line::Head(2),
                Line::Items(5..7),
            ]
        );
        assert_eq!(flow.line(flow.lines()), None);
        let summed: f32 = (0..flow.lines()).map(|line| flow.line_height(line)).sum();
        assert_eq!(f64::from(summed), flow.height());
        assert_eq!(flow.span(4), Some([70.0, 120.0]));
        assert_eq!(flow.span(5), Some([160.0, 210.0]));
        assert_eq!(flow.span(7), None);
        assert_eq!(flow.places(1..6), 0..7);
        assert_eq!(flow.places(2..5), 3..5);
        assert_eq!(flow.places(3..5), 0..0);
    }

    #[test]
    fn up_and_down_keep_the_column_across_groups() {
        let flow = Flow::new(&grouped(), sizes(3));
        assert_eq!(flow.vertically(1, 1), 4);
        // The last line is short.
        assert_eq!(flow.vertically(2, 1), 4);
        assert_eq!(flow.vertically(4, 1), 6);
        assert_eq!(flow.vertically(6, -1), 4);
        assert_eq!(flow.vertically(6, -2), 1);
        assert_eq!(flow.vertically(1, -1), 1);
        assert_eq!(flow.vertically(0, 99), 5);
        assert_eq!(flow.vertically(6, -99), 1);
    }

    #[test]
    fn a_band_touches_what_it_crosses() {
        let flow = Flow::new(&grouped(), sizes(3));
        assert_eq!(flow.touched([110.0, 250.0], [30.0, 80.0]), [1..3, 4..5]);
        // Only a heading.
        assert_eq!(
            flow.touched([0.0, 300.0], [121.0, 139.0]),
            [] as [Range<usize>; 0]
        );
        assert_eq!(flow.touched([0.0, 10.0], [100.0, 900.0]), [3..4, 5..6]);
        assert_eq!(
            flow.touched([301.0, 400.0], [0.0, 900.0]),
            [] as [Range<usize>; 0]
        );
        assert_eq!(
            flow.touched([-20.0, -10.0], [0.0, 900.0]),
            [] as [Range<usize>; 0]
        );
        let empty = Flow::new(&plain(0), sizes(3));
        assert_eq!(
            empty.touched([0.0, 100.0], [0.0, 100.0]),
            [] as [Range<usize>; 0]
        );
        assert_eq!((empty.lines(), empty.height()), (0, 0.0));
    }

    #[test]
    fn a_long_list_is_found_through_quickly_and_exactly() {
        let flow = Flow::new(&plain(1_000_000), sizes(1));
        assert_eq!(flow.line(999_999), Some(Line::Items(999_999..1_000_000)));
        assert_eq!(flow.span(999_999), Some([49_999_950.0, 50_000_000.0]));
    }
}
