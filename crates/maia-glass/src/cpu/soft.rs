//! The blurred ground of a piece of glass, made small so that it is made fast.

use std::ops::Range;

use super::rows::{Cell, LANES, Many, Seen, between, blur, spread};
use super::{Look, offset, px, whole};
use crate::model::{Deep, Material, Tone};

/// Pixels that glass looks at: rows of blue, green, red and opacity, multiplied with the opacity.
#[derive(Clone, Copy)]
pub(crate) struct Ground<'a> {
    pub pixels: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: usize,
    pub width: usize,
    pub height: usize,
    /// How many columns and rows of `pixels` lie before its first one.
    pub skip: [usize; 2],
    /// Where in it the piece begins: it may reach further than the piece, and the piece may reach
    /// out of it, where the window ends.
    pub at: [i32; 2],
}

impl<'a> Ground<'a> {
    /// The same without the first pixels, so that the cells of a picture `step` times smaller
    /// begin where the piece does. Without this a piece would flicker when it moves.
    fn aligned(self, step: usize) -> Self {
        let step = i32::try_from(step).unwrap_or(1);
        let over = self
            .at
            .map(|at| usize::try_from(at.rem_euclid(step)).unwrap_or(0));
        let [left, top] = over;
        if left >= self.width || top >= self.height {
            return self;
        }
        let [skipped, above] = self.skip;
        Ground {
            skip: [skipped + left, above + top],
            width: self.width - left,
            height: self.height - top,
            at: self.at.map(|at| at - at.rem_euclid(step)),
            ..self
        }
    }

    /// Only its first row, or its last one. The first is that before any were left out.
    fn outermost(self, last: bool) -> Self {
        let [left, top] = self.skip;
        Ground {
            skip: [left, if last { top + self.height - 1 } else { 0 }],
            height: 1,
            ..self
        }
    }

    /// The outermost pixels of row `y`, the first being that before any were left out.
    pub(super) fn ends(&self, y: usize) -> [[u8; 4]; 2] {
        let [left, top] = self.skip;
        let from = (y + top) * self.stride;
        [0, left + self.width - 1].map(|x| {
            let pixel = self
                .pixels
                .get(from + x * 4..)
                .and_then(<[u8]>::first_chunk);
            pixel.copied().unwrap_or_default()
        })
    }

    pub(super) fn row(&self, y: usize) -> &'a [u8] {
        let [left, top] = self.skip;
        let from = (y + top) * self.stride + left * 4;
        self.pixels
            .get(from..from + self.width * 4)
            .unwrap_or_default()
    }
}

/// A colour of glass in the order of the screen: blue, green, red, and an opacity that is always
/// whole. They are counted in 32nds of a byte, so that four of them fit into 16 bits.
pub(crate) type Fine = [u16; 4];
/// What a byte is worth in [`Fine`].
const FINE: f32 = 32.0;

/// The small picture, and the memory it is made in.
#[derive(Default)]
pub(crate) struct Soft {
    pub width: usize,
    pub height: usize,
    /// How many pixels of the ground one of its pixels stands for, along each side.
    pub step: usize,
    /// Where in the ground it was made of the piece begins, in pixels.
    pub at: [i32; 2],
    pub cells: Vec<Fine>,
    /// The ground, as many times smaller as its blur allows, and blurred. The fourth of each cell
    /// is then the share of the ground itself.
    middle: Vec<Cell>,
    wide: Vec<Cell>,
    /// The ground far around, for each cell of `middle`.
    far: Vec<Cell>,
    halo: Vec<Cell>,
    spare: Vec<Cell>,
    rows: Rows,
}

/// The cells of `middle`, counted from the left top corner of the ground.
struct Near {
    columns: Range<usize>,
    lines: Range<usize>,
    /// How many pixels a cell is wide and high.
    step: usize,
}

/// The cells of `step` pixels that a piece covers which is `long` pixels long and begins `from`
/// pixels into the ground, and `more` at both ends. There are `count` cells. A piece that lies
/// beyond all of them sees the nearest one.
fn under(from: i32, long: f32, step: usize, more: usize, count: usize) -> Range<usize> {
    let (from, step, more) = (offset(from), px(step), px(more));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is brought into the range first"
    )]
    let whole = |place: f32| place.clamp(0.0, px(count)) as usize;
    let first = whole((from / step).floor() - more).min(count.saturating_sub(1));
    let end = whole(((from + long) / step).ceil() + more);
    first..end.max(first + 1).min(count)
}

/// Rows that are made one after the other in the same memory.
#[derive(Default)]
struct Rows {
    line: Vec<Cell>,
    sums: Vec<u16>,
    /// Two rows of `middle` and `far`, as wide as the ground, and which ones. A colour lies there
    /// in one piece: all reds, all greens, all blues, the shares, and the three of `far`.
    wide: [Vec<f32>; 2],
    which: [Option<usize>; 2],
    /// What lies between the two, the ground itself, and the brightness that is added to it.
    mixed: Vec<f32>,
}

/// The piece that is looked through, which decides how much is blurred where.
#[derive(Clone, Copy)]
pub(crate) struct Through {
    /// In pixels.
    pub size: [f32; 2],
    pub radius: f32,
    /// How many pixels a point has.
    pub scale: f32,
}

impl Through {
    /// How far inside a point is, from 0 at the edge to 1 in the middle.
    fn inside(&self, x: f32, y: f32) -> f32 {
        let [width, height] = self.size.map(|side| side / 2.0);
        let room = width.min(height).max(1.0);
        let radius = self.radius.clamp(0.0, room);
        let (x, y) = ((x - width).abs() - width, (y - height).abs() - height);
        let (x, y) = (x + radius, y + radius);
        let out = x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius;
        (-out / room).clamp(0.0, 1.0)
    }
}

/// How many times smaller the picture for a blur of `sigma` pixels can be.
pub(crate) fn step_for(sigma: f32) -> usize {
    [(32.0, 16), (12.0, 8), (8.0, 6), (5.0, 4), (2.5, 2)]
        .into_iter()
        .find_map(|(least, step)| (sigma >= least).then_some(step))
        .unwrap_or(1)
}

/// What is left to blur of `sigma` pixels in a picture `step` times smaller, counted in its
/// pixels: making it small and large again blurs too.
pub(crate) fn remains(sigma: f32, step: usize) -> f32 {
    let step = px(step);
    let already = if step > 1.0 {
        (step * step - 1.0) / 12.0 + step * step / 6.0
    } else {
        0.0
    };
    (sigma * sigma - already).max(0.0).sqrt() / step
}

/// How many cells beyond the picture a blur of `sigma` cells sees.
pub(crate) fn margin(sigma: f32) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is brought into the range first"
    )]
    let cells = (sigma * 2.5).clamp(0.0, 64.0) as usize;
    cells + 1
}

impl Soft {
    /// Looks at `ground`, blurs it and gives it the colours of glass. Where the ground lets light
    /// through, `behind` is what is there.
    pub(crate) fn look(
        &mut self,
        ground: Ground<'_>,
        through: Through,
        material: &Material,
        behind: f32,
    ) {
        let (blurs, tone) = (&material.blur, &material.tone);
        let sigma = |points: f32| {
            let sigma = points * through.scale;
            if sigma.is_finite() {
                sigma.clamp(0.0, 2048.0)
            } else {
                0.0
            }
        };
        // Where glass is thick what is not blurred is faint, and need not be sharper than a point
        self.step = if blurs.far > 0.0 && through.scale >= 1.5 {
            2
        } else {
            1
        };
        let middle = sigma(blurs.middle);
        let times = (step_for(middle * material.coarse()) / self.step).max(1);
        let step = self.step * times;
        let ground = ground.aligned(step);
        let seen = Seen { ground, behind };
        self.at = ground.at;
        self.width = ground.width.div_ceil(self.step);
        self.height = ground.height.div_ceil(self.step);
        // Around the piece only as much is made as a blur brings into it
        let margin = margin(remains(sigma(blurs.wide).max(middle), step));
        let [left, top] = self.at;
        let [wide, high] = through.size;
        let columns = under(left, wide, step, margin, ground.width.div_ceil(step));
        let lines = under(top, high, step, margin, ground.height.div_ceil(step));
        let width = columns.len();
        if width == 0 || lines.is_empty() {
            self.cells.clear();
            return;
        }
        self.middle.clear();
        for y in lines.clone() {
            let (sums, to) = (&mut self.rows.sums, &mut self.middle);
            let rows = y * step..(y + 1) * step;
            seen.shrunk(rows, step, columns.clone(), sums, to);
        }
        let near = Near {
            columns,
            lines,
            step,
        };
        self.surroundings(&seen, sigma(blurs.far), &near);
        self.wide.clear();
        self.wide.extend_from_slice(&self.middle);
        let mut run = |cells: &mut Vec<Cell>, sigma| {
            let line = &mut self.rows.line;
            blur(cells, &mut self.spare, line, width, remains(sigma, step));
        };
        run(&mut self.middle, middle);
        run(&mut self.wide, sigma(blurs.wide));
        let [from_x, from_y] = self.at.map(offset);
        let wide = self.wide.chunks_exact(width);
        let rows = self.middle.chunks_exact_mut(width).zip(wide);
        for (y, rows) in near.lines.clone().zip(rows) {
            let down = (px(y) + 0.5) * px(step) - from_y;
            let veil = material.veil.as_ref();
            let under = veil.map(|veil| veil.shares(down, through.size[1]));
            for (x, (cell, wide)) in near.columns.clone().zip(rows.0.iter_mut().zip(rows.1)) {
                let inside = through.inside((px(x) + 0.5) * px(step) - from_x, down);
                let [sharp, share] = under.unwrap_or_else(|| blurs.shares(inside));
                *cell = toward(*cell, *wide, share / (1.0 - sharp).max(0.01));
                let [.., last] = cell;
                *last = sharp;
            }
        }
        self.colored(&seen, through, tone, &near);
    }

    /// Lays the ground over its blurred self, as much of it as is left, and gives all of it the
    /// colours of glass.
    fn colored(&mut self, seen: &Seen<'_>, through: Through, tone: &Tone, near: &Near) {
        // Only what lies under the piece is ever looked at
        let ([left, top], [wide, high]) = (self.at, through.size);
        let columns = under(left, wide, self.step, 2, self.width);
        let lines = under(top, high, self.step, 2, self.height);
        let (times, width) = (near.step / self.step, near.columns.len());
        let look = |at: usize, near: &Range<usize>| {
            let from = offset(whole(near.start * times));
            Look::at(px(at) + 0.5 - from, times, near.len())
        };
        let looks: Vec<Look> = columns.clone().map(|x| look(x, &near.columns)).collect();
        let count = columns.len().max(1);
        let Rows {
            sums,
            wide,
            which,
            mixed,
            ..
        } = &mut self.rows;
        *which = [None; 2];
        for row in &mut *wide {
            row.resize(count * 7, 0.0);
        }
        mixed.resize(count * 11, 0.0);
        // What is left of an earlier piece lies where nobody looks
        self.cells.resize(self.width * self.height, [0; 4]);
        let rows = self.cells.chunks_exact_mut(self.width.max(1)).enumerate();
        for (y, row) in rows.take(lines.end).skip(lines.start) {
            let down = look(y, &near.lines);
            let both = [down.first, down.second].map(|y| Some(usize::from(y)));
            if which.last() == both.first() {
                wide.reverse();
                which.reverse();
            }
            for ((row, which), y) in wide.iter_mut().zip(&mut *which).zip(both) {
                if let (Some(at), true) = (y, *which != y) {
                    let (soft, far) = row.split_at_mut(count * 4);
                    spread(line(&self.middle, at, width), &looks, soft);
                    spread(line(&self.far, at, width), &looks, far);
                    *which = y;
                }
            }
            let (now, rest) = mixed.split_at_mut(count * 7);
            let [above, below] = &*wide;
            between(above, below, part(down.share), now);
            let Some(row) = row.get_mut(columns.clone()) else {
                continue;
            };
            let [r, g, b, lit] = parts(rest, count);
            seen.sharp(y, self.step, &columns, sums, [&mut *r, &mut *g, &mut *b]);
            colors(tone, parts(now, count), [r, g, b, lit], row);
        }
    }

    /// What the ground is far around each cell of `middle`.
    ///
    /// So wide a blur sees much that lies beyond the window. macOS shows it the outermost pixels
    /// there, so the small picture gets a margin of those.
    fn surroundings(&mut self, seen: &Seen<'_>, sigma: f32, near: &Near) {
        self.far.clear();
        if sigma <= 0.0 {
            self.far.resize(self.middle.len(), [0.0; 4]);
            return;
        }
        let step = near.step;
        let sigma = sigma / px(step);
        let times = step_for(sigma);
        let sigma = remains(sigma, times);
        let margin = margin(sigma);
        let fine = times * step;
        let small = seen.ground.width.div_ceil(fine);
        let rows = seen.ground.height.div_ceil(fine);
        let wide = small + 2 * margin;
        self.halo.clear();
        self.halo.reserve(wide * (rows + 2 * margin));
        self.beyond(seen, false, fine, margin);
        for y in 0..rows {
            let rows = y * fine..(y + 1) * fine;
            let [first, last] = seen.ends(rows.clone());
            self.halo.extend(std::iter::repeat_n(first, margin));
            seen.shrunk(rows, fine, 0..small, &mut self.rows.sums, &mut self.halo);
            self.halo.extend(std::iter::repeat_n(last, margin));
        }
        self.beyond(seen, true, fine, margin);
        let Rows { line: cells, .. } = &mut self.rows;
        blur(&mut self.halo, &mut self.spare, cells, wide, sigma);
        let beyond = px(margin * times);
        let look = |at, count| Look::at(px(at) + 0.5 + beyond, times, count);
        let across: Vec<Look> = near.columns.clone().map(|x| look(x, wide)).collect();
        for y in near.lines.clone() {
            let down = look(y, rows + 2 * margin);
            let above = line(&self.halo, down.first.into(), wide);
            let below = line(&self.halo, down.second.into(), wide);
            self.far.extend(across.iter().map(|across| {
                let (a, b) = (across.first.into(), across.second.into());
                let right = part(across.share);
                let top = toward(one(above, a), one(above, b), right);
                let foot = toward(one(below, a), one(below, b), right);
                toward(top, foot, part(down.share))
            }));
        }
    }

    /// Adds `margin` rows to the halo that repeat the first or the `last` row of the ground. A cell
    /// of the halo stands for `fine` pixels.
    fn beyond(&mut self, seen: &Seen<'_>, last: bool, fine: usize, margin: usize) {
        let seen = Seen {
            ground: seen.ground.outermost(last),
            ..*seen
        };
        let [first, last] = seen.ends(0..1);
        let Rows { line, sums, .. } = &mut self.rows;
        line.clear();
        line.extend(std::iter::repeat_n(first, margin));
        let count = seen.ground.width.div_ceil(fine);
        seen.shrunk(0..1, fine, 0..count, sums, line);
        line.extend(std::iter::repeat_n(last, margin));
        for _ in 0..margin {
            self.halo.extend_from_slice(line);
        }
    }

    /// How much memory it holds.
    pub(crate) fn bytes(&self) -> usize {
        let rows = &self.rows;
        let cells = [
            &self.middle,
            &self.wide,
            &self.far,
            &self.halo,
            &self.spare,
            &rows.line,
        ];
        let numbers = rows.wide.iter().chain([&rows.mixed]);
        self.cells.capacity() * size_of::<Fine>()
            + cells.iter().map(|cells| cells.capacity()).sum::<usize>() * size_of::<Cell>()
            + numbers.map(Vec::capacity).sum::<usize>() * size_of::<f32>()
            + rows.sums.capacity() * size_of::<u16>()
    }
}

/// 256ths as a share from 0 to 1.
pub(super) fn part(share: u16) -> f32 {
    f32::from(share) / 256.0
}

/// Cuts a row into `N` parts that are `count` long.
fn parts<const N: usize>(row: &mut [f32], count: usize) -> [&mut [f32]; N] {
    let mut all = row.chunks_exact_mut(count);
    std::array::from_fn(|_| all.next().unwrap_or_default())
}

/// Lays as much of the ground itself as is left over its blurred self, `soft`, and writes the
/// colours of glass over that to `to`. `sharp` has the ground, and room for one number more.
fn colors(tone: &Tone, soft: [&mut [f32]; 7], sharp: [&mut [f32]; 4], to: &mut [Fine]) {
    let [soft_r, soft_g, soft_b, share, far_r, far_g, far_b] = soft;
    let [r, g, b, lit] = sharp;
    for (sharp, soft) in [(&mut *r, soft_r), (&mut *g, soft_g), (&mut *b, soft_b)] {
        for ((sharp, soft), share) in sharp.iter_mut().zip(soft).zip(&*share) {
            *sharp = *soft + (*sharp - *soft) * share;
        }
    }
    let here = || r.iter().zip(&*g).zip(&*b);
    if tone.curve.is_some() {
        for (lit, ((r, g), b)) in lit.iter_mut().zip(here()) {
            *lit = tone.lit([*r, *g, *b]);
        }
    } else {
        lit.fill(0.0);
    }
    let far = [&*far_r, &*far_g, &*far_b];
    let here = [&mut *r, &mut *g, &mut *b];
    // A loop for each kind of glass, without a question in it
    match tone.deep {
        _ if tone.thick <= 0.0 => over_row(
            Tone {
                thick: 0.0,
                ..*tone
            },
            here,
            far,
            lit,
        ),
        Deep::Layered => over_row(
            Tone {
                deep: Deep::Layered,
                ..*tone
            },
            here,
            far,
            lit,
        ),
        Deep::Summed(table) => over_row(
            Tone {
                deep: Deep::Summed(table),
                ..*tone
            },
            here,
            far,
            lit,
        ),
    }
    for (to, ((r, g), b)) in to.iter_mut().zip(r.iter().zip(&*g).zip(&*b)) {
        *to = [fine(*b), fine(*g), fine(*r), WHOLE];
    }
}

/// Gives the ground `here` the colours of glass.
#[inline]
fn over_row(tone: Tone, here: [&mut [f32]; 3], far: [&[f32]; 3], lit: &[f32]) {
    let ([r, g, b], [far_r, far_g, far_b]) = (here, far);
    let (r, last_r) = r.as_chunks_mut::<LANES>();
    let (g, last_g) = g.as_chunks_mut::<LANES>();
    let (b, last_b) = b.as_chunks_mut::<LANES>();
    let (far_r, last_far_r) = far_r.as_chunks::<LANES>();
    let (far_g, last_far_g) = far_g.as_chunks::<LANES>();
    let (far_b, last_far_b) = far_b.as_chunks::<LANES>();
    let (lit, last_lit) = lit.as_chunks::<LANES>();
    let far = far_r.iter().zip(far_g).zip(far_b);
    let all = r.iter_mut().zip(g).zip(b).zip(far).zip(lit);
    for ((((r, g), b), ((far_r, far_g), far_b)), lit) in all {
        let (here, far) = (
            [Many(*r), Many(*g), Many(*b)],
            [Many(*far_r), Many(*far_g), Many(*far_b)],
        );
        [*r, *g, *b] = tone.over_lit(here, far, Many(*lit)).map(|Many(all)| all);
    }
    let far = last_far_r.iter().zip(last_far_g).zip(last_far_b);
    let rest = last_r.iter_mut().zip(last_g).zip(last_b).zip(far);
    for ((((r, g), b), ((far_r, far_g), far_b)), lit) in rest.zip(last_lit) {
        [*r, *g, *b] = tone.over_lit([*r, *g, *b], [*far_r, *far_g, *far_b], *lit);
    }
}

/// All of it as [`Fine`] has it.
const WHOLE: u16 = 255 * 32;

/// A share from 0 to 1 as [`Fine`] has it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the last 16 bits are all there is of the number"
)]
#[inline]
fn fine(c: f32) -> u16 {
    // From this number on the steps between two numbers are whole, so that the last bits of a sum
    // with it are the other number. Processors do this much faster than what `as` stands for
    const STEPS: f32 = 8_388_608.0;
    (c.clamp(0.0, 1.0) * (255.0 * FINE) + STEPS).to_bits() as u16
}

/// Row `y` of a picture `width` wide.
pub(super) fn line<T>(cells: &[T], y: usize, width: usize) -> &[T] {
    cells.get(y * width..(y + 1) * width).unwrap_or_default()
}

/// One of a row, or nothing where the row has ended.
#[inline]
pub(super) fn one<T: Copy + Default>(row: &[T], at: usize) -> T {
    row.get(at).copied().unwrap_or_default()
}

/// `share` of the way from `a` to `b`.
#[inline]
fn toward(a: Cell, b: Cell, share: f32) -> Cell {
    let ([a0, a1, a2, a3], [b0, b1, b2, b3]) = (a, b);
    [
        a0 + (b0 - a0) * share,
        a1 + (b1 - a1) * share,
        a2 + (b2 - a2) * share,
        a3 + (b3 - a3) * share,
    ]
}
