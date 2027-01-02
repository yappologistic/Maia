//! What is done to whole rows of pixels at once.
//!
//! The loops here are short and know nothing but numbers that lie one after the other, so that the
//! compiler can use instructions that take many of them. Most of the time the processor spends on
//! glass is spent here.

use std::ops::{Add, Mul, Range, Sub};

use super::soft::{Ground, line};
use super::{Look, px};
use crate::model::Number;

/// A colour while it is blurred: red, green, blue from 0 to 1, and one that is not used.
pub(super) type Cell = [f32; 4];

/// How many pixels are given their colour at once.
pub(super) const LANES: usize = 8;

/// The same number of so many pixels. Each step of a formula is done for all of them before the next
/// one, which is how a processor can take many at once.
#[derive(Clone, Copy)]
pub(super) struct Many(pub [f32; LANES]);

impl Many {
    #[inline]
    fn with(self, other: Self, both: impl Fn(f32, f32) -> f32) -> Self {
        let mut out = self;
        for (out, other) in out.0.iter_mut().zip(other.0) {
            *out = both(*out, other);
        }
        out
    }
}

impl Add for Many {
    type Output = Self;

    #[inline]
    fn add(self, other: Self) -> Self {
        self.with(other, |one, other| one + other)
    }
}

impl Sub for Many {
    type Output = Self;

    #[inline]
    fn sub(self, other: Self) -> Self {
        self.with(other, |one, other| one - other)
    }
}

impl Mul for Many {
    type Output = Self;

    #[inline]
    fn mul(self, other: Self) -> Self {
        self.with(other, |one, other| one * other)
    }
}

impl Number for Many {
    #[inline]
    fn of(number: f32) -> Self {
        Self([number; LANES])
    }

    #[inline]
    fn within(self, least: f32, most: f32) -> Self {
        Self(self.0.map(|c| c.clamp(least, most)))
    }
}

/// The ground, and how bright it is behind where it lets light through.
pub(super) struct Seen<'a> {
    pub ground: Ground<'a>,
    pub behind: f32,
}

impl Seen<'_> {
    /// Adds up `rows` of the ground, column by column. Returns how many there were: where they are
    /// more than `sums` has room for, some are left out.
    fn columns(&self, rows: Range<usize>, columns: Range<usize>, sums: &mut Vec<u16>) -> usize {
        let rows = rows.start..rows.end.min(self.ground.height);
        let bytes = columns.start * 4..columns.end.min(self.ground.width) * 4;
        sums.clear();
        sums.resize(bytes.len(), 0);
        let rows = rows.clone().step_by(rows.len().div_ceil(256).max(1));
        for y in rows.clone() {
            let row = self.ground.row(y).get(bytes.clone()).unwrap_or_default();
            for (sum, byte) in sums.iter_mut().zip(row) {
                *sum += u16::from(*byte);
            }
        }
        rows.len()
    }

    /// Adds a row of cells to `to`: the averages of `rows` of the ground, of which `step` columns
    /// make a cell. Only the cells in `cells` are made.
    pub(super) fn shrunk(
        &self,
        rows: Range<usize>,
        step: usize,
        cells: Range<usize>,
        sums: &mut Vec<u16>,
        to: &mut Vec<Cell>,
    ) {
        let rows = self.columns(rows, cells.start * step..cells.end * step, sums);
        to.extend(sums.chunks(step * 4).map(|cell| {
            let sum = added(cell.as_chunks::<4>().0);
            let [r, g, b] = self.color(sum, share(rows, cell.len() / 4));
            [r, g, b, 0.0]
        }));
    }

    /// The averages of the outermost pixels of `rows`, on the left and on the right.
    pub(super) fn ends(&self, rows: Range<usize>) -> [Cell; 2] {
        let rows = rows.start..rows.end.min(self.ground.height);
        let mut sums = [[0_u32; 4]; 2];
        for y in rows.clone() {
            for (sum, pixel) in sums.iter_mut().zip(self.ground.ends(y)) {
                for (sum, byte) in sum.iter_mut().zip(pixel) {
                    *sum += u32::from(byte);
                }
            }
        }
        sums.map(|sum| {
            let [r, g, b] = self.color(sum, share(rows.len(), 1));
            [r, g, b, 0.0]
        })
    }

    /// The same for cells that are `N` / 4 pixels wide, with each colour for itself.
    fn split<const N: usize>(
        &self,
        rows: Range<usize>,
        cells: &Range<usize>,
        sums: &mut Vec<u16>,
        to: [&mut [f32]; 3],
    ) {
        let step = N / 4;
        let rows = self.columns(rows, cells.start * step..cells.end * step, sums);
        let (whole, rest) = sums.as_chunks::<N>();
        let [r, g, b] = to;
        let mut to = r.iter_mut().zip(g).zip(b);
        let every = share(rows, step);
        for (cell, ((r, g), b)) in whole.iter().zip(&mut to) {
            [*r, *g, *b] = self.color(added(cell.as_chunks::<4>().0), every);
        }
        if let (Some(last), Some(((r, g), b))) = (rest.as_chunks::<4>().0.first(), to.next()) {
            [*r, *g, *b] = self.color(added(&[*last]), share(rows, 1));
        }
    }

    /// The ground itself, a cell to one or two pixels, with each colour for itself.
    pub(super) fn sharp(
        &self,
        y: usize,
        step: usize,
        cells: &Range<usize>,
        sums: &mut Vec<u16>,
        to: [&mut [f32]; 3],
    ) {
        let rows = y * step..(y + 1) * step;
        if step == 2 {
            self.split::<8>(rows, cells, sums, to);
        } else {
            self.split::<4>(rows, cells, sums, to);
        }
    }

    /// The colour of a sum of bytes, which are blue, green, red and opacity.
    #[inline]
    fn color(&self, sum: [u32; 4], share: f32) -> [f32; 3] {
        #[expect(clippy::cast_precision_loss, reason = "it is a few thousand bytes")]
        let [b, g, r, a] = sum.map(|c| c as f32 * share);
        let through = (1.0 - a).max(0.0) * self.behind;
        [r + through, g + through, b + through]
    }
}

/// The sum of some columns.
#[inline]
fn added(columns: &[[u16; 4]]) -> [u32; 4] {
    columns.iter().fold([0; 4], |[a, b, c, d], column| {
        let [e, f, g, h] = column.map(u32::from);
        [a + e, b + f, c + g, d + h]
    })
}

/// What one byte of so many pixels adds to their average.
fn share(rows: usize, columns: usize) -> f32 {
    1.0 / px((rows * columns * 255).max(1))
}

/// Blurs a picture by `sigma` of its pixels. A narrow bell curve is laid over it as it is. For a
/// wide one three averages in a row do, which are as good and do not get slower with the width.
pub(super) fn blur(
    cells: &mut Vec<Cell>,
    spare: &mut Vec<Cell>,
    line: &mut Vec<Cell>,
    width: usize,
    sigma: f32,
) {
    if sigma < 0.1 || cells.is_empty() || width == 0 {
        return;
    }
    let window = Window::of(sigma);
    let bell = (sigma < NARROW).then(|| bell(sigma));
    spare.clear();
    spare.resize(cells.len(), [0.0; 4]);
    // Rows are added to rows much faster than cells to their neighbours, so the picture is laid on
    // its side for the other direction
    let mut wide = width;
    for _ in 0..2 {
        if let Some(bell) = &bell {
            under_bell(bell, cells, spare, wide);
            std::mem::swap(cells, spare);
        } else {
            for _ in 0..3 {
                window.down(cells, spare, line, wide);
                std::mem::swap(cells, spare);
            }
        }
        let high = cells.len() / wide;
        for (x, to) in spare.chunks_exact_mut(high).enumerate() {
            let column = cells.iter().skip(x).step_by(wide);
            for (to, from) in to.iter_mut().zip(column) {
                *to = *from;
            }
        }
        std::mem::swap(cells, spare);
        wide = high;
    }
}

/// Up to this width, in cells, a bell curve costs no more than three averages.
const NARROW: f32 = 2.1;
/// How many cells it reaches to one side, which is three times its width.
const REACH: usize = 7;

/// What the cell itself counts in a bell curve, and then each pair of cells further out.
fn bell(sigma: f32) -> [f32; REACH] {
    let mut bell = [0.0; REACH];
    if sigma < 0.6 {
        // Read at so few cells it is too narrow: both neighbours count as much as it takes
        let spread = sigma * sigma;
        let [middle, side, ..] = &mut bell;
        (*middle, *side) = (1.0 - spread, 0.5 * spread);
        return bell;
    }
    for (away, part) in bell.iter_mut().enumerate() {
        let away = px(away) / sigma;
        *part = (-0.5 * away * away).exp();
    }
    let all = 2.0 * bell.iter().sum::<f32>() - 1.0;
    bell.map(|part| part / all)
}

/// Lays `bell` over each column.
fn under_bell(bell: &[f32; REACH], from: &[Cell], to: &mut [Cell], width: usize) {
    let last = (from.len() / width).saturating_sub(1);
    let row = |y: usize| line(from, y.min(last), width).as_flattened();
    for (y, out) in to.chunks_exact_mut(width).enumerate() {
        let out = out.as_flattened_mut();
        for (away, part) in bell.iter().enumerate() {
            let both = row(y.saturating_sub(away)).iter().zip(row(y + away));
            let cells = out.iter_mut().zip(both);
            if away == 0 {
                cells.for_each(|(out, (cell, _))| *out = cell * part);
            } else if *part > 1e-4 {
                cells.for_each(|(out, (above, below))| *out += (above + below) * part);
            }
        }
    }
}

/// An average over a stretch whose ends count only in part, so that it can have any width.
#[derive(Clone, Copy)]
struct Window {
    whole: usize,
    part: f32,
    share: f32,
}

impl Window {
    /// Three of these in a row blur by `sigma`.
    fn of(sigma: f32) -> Self {
        let want = sigma * sigma / 3.0;
        let mut whole = 0_u16;
        // The spread of an average over `whole` cells on both sides is `n (n + 1) / 3`
        while whole < 200 && f32::from((whole + 1) * (whole + 2)) / 3.0 <= want {
            whole += 1;
        }
        let n = f32::from(whole);
        let count = 2.0 * n + 1.0;
        let spread = n * (n + 1.0) * count / 3.0;
        let part = (want * count - spread) / (2.0 * ((n + 1.0) * (n + 1.0) - want));
        let part = part.clamp(0.0, 1.0);
        Self {
            whole: usize::from(whole),
            part,
            share: 1.0 / (count + 2.0 * part),
        }
    }

    fn down(&self, from: &[Cell], to: &mut [Cell], sum: &mut Vec<Cell>, width: usize) {
        let last = (from.len() / width).saturating_sub(1);
        let row = |y: usize| line(from, y.min(last), width).as_flattened();
        let (n, part, share) = (self.whole, self.part, self.share);
        sum.clear();
        sum.resize(width, [0.0; 4]);
        let sum = sum.as_flattened_mut();
        for i in 0..=2 * n {
            for (sum, c) in sum.iter_mut().zip(row(i.saturating_sub(n))) {
                *sum += c;
            }
        }
        for (y, out) in to.chunks_exact_mut(width).enumerate() {
            let before = row(y.saturating_sub(n + 1)).iter();
            let (after, leaves) = (row(y + n + 1), row(y.saturating_sub(n)));
            let out = out.as_flattened_mut().iter_mut().zip(sum.iter_mut());
            let ends = before.zip(after).zip(leaves);
            for ((out, sum), ((before, after), leaves)) in out.zip(ends) {
                *out = (*sum + (before + after) * part) * share;
                *sum += after - leaves;
            }
        }
    }
}

/// Writes `share` of the way from `a` to `b` to `to`.
pub(super) fn between(a: &[f32], b: &[f32], share: f32, to: &mut [f32]) {
    for (to, (a, b)) in to.iter_mut().zip(a.iter().zip(b)) {
        *to = a + (b - a) * share;
    }
}

/// Takes a look at a row of cells for each pixel of a larger row. `to` has the reds of all of
/// them first, then the greens, the blues, and the fourth numbers if there is room.
pub(super) fn spread(from: &[Cell], looks: &[Look], to: &mut [f32]) {
    for (which, to) in to.chunks_exact_mut(looks.len().max(1)).enumerate() {
        for (to, look) in to.iter_mut().zip(looks) {
            let at = |at: u16| {
                let cell = from.get(usize::from(at));
                cell.and_then(|cell| cell.get(which)).map_or(0.0, |c| *c)
            };
            let (a, b) = (at(look.first), at(look.second));
            *to = a + (b - a) * super::soft::part(look.share);
        }
    }
}
