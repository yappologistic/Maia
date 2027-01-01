//! The blurred ground of a piece of glass, made small so that it is made fast.

use super::{Look, offset, px};
use crate::model::Material;

/// Pixels that glass looks at: rows of blue, green, red and opacity, multiplied with the opacity.
#[derive(Clone, Copy)]
pub(crate) struct Ground<'a> {
    pub pixels: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: usize,
    pub width: usize,
    pub height: usize,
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
        let from = top * self.stride + left * 4;
        Ground {
            pixels: self.pixels.get(from..).unwrap_or_default(),
            width: self.width - left,
            height: self.height - top,
            at: self.at.map(|at| at - at.rem_euclid(step)),
            ..self
        }
    }

    fn row(&self, y: usize) -> &'a [u8] {
        let from = y * self.stride;
        self.pixels
            .get(from..from + self.width * 4)
            .unwrap_or_default()
    }
}

/// A colour in the small picture: red, green, blue, and one that is not used. While it is
/// blurred it is counted from 0 to 1, afterwards in 64ths of a byte.
type Cell = [f32; 4];
pub(crate) type Fine = [i16; 4];
/// What a byte is worth in [`Fine`].
pub(crate) const FINE: f32 = 64.0;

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
    work: Vec<Cell>,
    spare: Vec<Cell>,
    sums: Vec<[u32; 4]>,
    line: Vec<Cell>,
    /// The blurred picture, smaller than `work`. The fourth of each cell is the share of the
    /// ground itself.
    middle: Vec<Cell>,
    wide: Vec<Cell>,
    /// The ground far around, for each cell of `middle`.
    far: Vec<Cell>,
    fars: Vec<Cell>,
    around: Vec<Cell>,
    halo: Vec<Cell>,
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
        let (blur, tone) = (&material.blur, &material.tone);
        let sigma = |points: f32| {
            let sigma = points * through.scale;
            if sigma.is_finite() {
                sigma.clamp(0.0, 2048.0)
            } else {
                0.0
            }
        };
        // Where glass is thick what is not blurred is faint, and need not be sharper than a point
        self.step = if blur.far > 0.0 && through.scale >= 1.5 {
            2
        } else {
            1
        };
        let middle = sigma(blur.middle);
        let times = (step_for(middle * 0.8) / self.step).max(1);
        let step = self.step * times;
        let ground = ground.aligned(step);
        self.at = ground.at;
        self.width = ground.width.div_ceil(self.step);
        self.height = ground.height.div_ceil(self.step);
        self.shrink(ground, behind);
        let width = self.width.div_ceil(times);
        less(
            &self.work,
            self.width,
            times,
            &mut self.middle,
            &mut self.line,
        );
        self.surroundings(sigma(blur.far), step, width);
        self.wide.clear();
        self.wide.extend_from_slice(&self.middle);
        let mut run = |cells: &mut [Cell], sigma| {
            run(
                cells,
                &mut self.spare,
                &mut self.line,
                width,
                remains(sigma, step),
            );
        };
        run(&mut self.middle, middle);
        run(&mut self.wide, sigma(blur.wide));
        let [from_x, from_y] = self.at.map(offset);
        for (y, rows) in self
            .middle
            .chunks_exact_mut(width.max(1))
            .zip(self.wide.chunks_exact(width.max(1)))
            .enumerate()
        {
            let down = (px(y) + 0.5) * px(step) - from_y;
            for (x, (cell, wide)) in rows.0.iter_mut().zip(rows.1).enumerate() {
                let inside = through.inside((px(x) + 0.5) * px(step) - from_x, down);
                let [sharp, share] = blur.shares(inside);
                *cell = toward(*cell, *wide, share / (1.0 - sharp).max(0.01));
                let [.., last] = cell;
                *last = sharp;
            }
        }
        let height = self.middle.len() / width.max(1);
        let looks: Vec<Look> = (0..self.width)
            .map(|x| Look::at(px(x) + 0.5, times, width))
            .collect();
        // Only what lies under the piece is ever looked at
        let [(left, right), (top, foot)] = {
            let [wide, high] = through.size;
            [(from_x, wide), (from_y, high)].map(|(from, long)| {
                let cell = px(self.step);
                (from / cell - 2.0, (from + long) / cell + 2.0)
            })
        };
        self.cells.clear();
        self.cells.reserve(self.work.len());
        for (y, row) in self.work.chunks_exact(self.width.max(1)).enumerate() {
            if px(y) < top || px(y) > foot {
                self.cells.resize(self.cells.len() + self.width, [0; 4]);
                continue;
            }
            let down = Look::at(px(y) + 0.5, times, height);
            let (first, second) = (down.first.into(), down.second.into());
            let share = part(down.share);
            self.line.clear();
            let above = line(&self.middle, first, width).iter();
            let below = line(&self.middle, second, width);
            self.line
                .extend(above.zip(below).map(|(a, b)| toward(*a, *b, share)));
            let above = line(&self.far, first, width).iter();
            let below = line(&self.far, second, width);
            self.fars.clear();
            self.fars
                .extend(above.zip(below).map(|(a, b)| toward(*a, *b, share)));
            for (x, (look, cell)) in looks.iter().zip(row).enumerate() {
                if px(x) < left || px(x) > right {
                    self.cells.push([0; 4]);
                    continue;
                }
                let (a, b, share) = (look.first.into(), look.second.into(), part(look.share));
                let soft = toward(one(&self.line, a), one(&self.line, b), share);
                let [.., sharp] = soft;
                let far = toward(one(&self.fars, a), one(&self.fars, b), share);
                let [r, g, b, _] = toward(soft, *cell, sharp);
                let [far_r, far_g, far_b, _] = far;
                let color = tone.over([r, g, b], [far_r, far_g, far_b]);
                let [r, g, b] = color.map(|c| to_fine(c * 255.0));
                self.cells.push([r, g, b, 0]);
            }
        }
    }

    /// What the ground is far around each cell of `middle`, which stand for `step` pixels and lie
    /// in rows of `width`.
    ///
    /// So wide a blur sees much that lies beyond the window. macOS shows it the outermost pixels
    /// there, so the small picture gets a margin of those.
    fn surroundings(&mut self, sigma: f32, step: usize, width: usize) {
        self.far.clear();
        if sigma <= 0.0 {
            self.far.resize(self.middle.len(), [0.0; 4]);
            return;
        }
        let sigma = sigma / px(step);
        let times = step_for(sigma);
        let small = width.div_ceil(times);
        less(&self.middle, width, times, &mut self.around, &mut self.line);
        let sigma = remains(sigma, times);
        let margin = margin(sigma);
        let wide = small + 2 * margin;
        let fine = times * step / self.step;
        let rows = self.around.len() / small.max(1);
        self.halo.clear();
        self.halo.reserve(wide * (rows + 2 * margin));
        self.beyond(0, fine, margin);
        for (y, row) in self.around.chunks_exact(small.max(1)).enumerate() {
            let (mut first, mut last) = ([0.0; 4], [0.0; 4]);
            let (from, to) = (y * fine, ((y + 1) * fine).min(self.height));
            let share = 1.0 / px((to - from).max(1));
            for y in from..to {
                let row = line(&self.work, y, self.width);
                add(&mut first, &one(row, 0), share);
                add(&mut last, &one(row, self.width - 1), share);
            }
            self.halo.extend(std::iter::repeat_n(first, margin));
            self.halo.extend_from_slice(row);
            self.halo.extend(std::iter::repeat_n(last, margin));
        }
        self.beyond(self.height - 1, fine, margin);
        run(&mut self.halo, &mut self.spare, &mut self.line, wide, sigma);
        let all = self.middle.len() / width.max(1);
        let beyond = px(margin * times);
        for y in 0..all {
            let down = Look::at(px(y) + 0.5 + beyond, times, rows + 2 * margin);
            let above = line(&self.halo, down.first.into(), wide);
            let below = line(&self.halo, down.second.into(), wide);
            for x in 0..width {
                let across = Look::at(px(x) + 0.5 + beyond, times, wide);
                let (a, b) = (across.first.into(), across.second.into());
                let right = part(across.share);
                let top = toward(one(above, a), one(above, b), right);
                let foot = toward(one(below, a), one(below, b), right);
                self.far.push(toward(top, foot, part(down.share)));
            }
        }
    }

    /// Adds `margin` rows to the halo that repeat row `y` of the ground, of which `fine` cells
    /// make one of the halo.
    fn beyond(&mut self, y: usize, fine: usize, margin: usize) {
        let row = line(&self.work, y, self.width);
        let (first, last) = (one(row, 0), one(row, self.width - 1));
        self.line.clear();
        self.line.extend(std::iter::repeat_n(first, margin));
        self.line.extend(row.chunks(fine).map(|cells| {
            let mut sum = [0.0; 4];
            let share = 1.0 / px(cells.len());
            for cell in cells {
                add(&mut sum, cell, share);
            }
            sum
        }));
        self.line.extend(std::iter::repeat_n(last, margin));
        for _ in 0..margin {
            self.halo.extend_from_slice(&self.line);
        }
    }

    fn shrink(&mut self, ground: Ground<'_>, behind: f32) {
        self.work.clear();
        self.work.reserve(self.width * self.height);
        self.sums.clear();
        self.sums.resize(self.width, [0; 4]);
        for first in (0..ground.height).step_by(self.step) {
            self.sums.fill([0; 4]);
            let rows = self.step.min(ground.height - first);
            for y in first..first + rows {
                add_row(&mut self.sums, ground.row(y), self.step);
            }
            for (x, sum) in self.sums.iter().enumerate() {
                let columns = self.step.min(ground.width - x * self.step);
                #[expect(clippy::cast_precision_loss, reason = "64 bytes at most")]
                let cell = {
                    let all = 1.0 / ((rows * columns * 255) as f32);
                    let [b, g, r, a] = sum.map(|c| c as f32 * all);
                    let through = (1.0 - a).max(0.0) * behind;
                    [r + through, g + through, b + through, 0.0]
                };
                self.work.push(cell);
            }
        }
    }

    /// How much memory it holds.
    pub(crate) fn bytes(&self) -> usize {
        self.cells.capacity() * size_of::<Fine>()
            + (self.work.capacity()
                + self.spare.capacity()
                + self.line.capacity()
                + self.middle.capacity()
                + self.wide.capacity()
                + self.halo.capacity()
                + self.far.capacity()
                + self.fars.capacity()
                + self.around.capacity())
                * size_of::<Cell>()
            + self.sums.capacity() * size_of::<[u32; 4]>()
    }
}

/// Makes a picture that lies in rows of `width` smaller: one cell for `times` by `times`.
fn less(from: &[Cell], width: usize, times: usize, to: &mut Vec<Cell>, sums: &mut Vec<Cell>) {
    to.clear();
    let width = width.max(1);
    for rows in from.chunks(width * times) {
        sums.clear();
        sums.resize(width.div_ceil(times), [0.0; 4]);
        for row in rows.chunks_exact(width) {
            for (sum, cells) in sums.iter_mut().zip(row.chunks(times)) {
                for cell in cells {
                    add(sum, cell, 1.0);
                }
            }
        }
        let high = rows.len() / width;
        for (x, sum) in sums.iter().enumerate() {
            let all = 1.0 / px(high * times.min(width - x * times));
            to.push(sum.map(|c| c * all));
        }
    }
}

/// Blurs a picture by `sigma` of its pixels: three averages in a row, which is as good as a bell
/// curve.
fn run(cells: &mut [Cell], spare: &mut Vec<Cell>, line: &mut Vec<Cell>, width: usize, sigma: f32) {
    if sigma < 0.1 || cells.is_empty() || width == 0 {
        return;
    }
    let window = Window::of(sigma);
    spare.clear();
    spare.resize(cells.len(), [0.0; 4]);
    for _ in 0..3 {
        let rows = cells.chunks_exact(width);
        for (from, to) in rows.zip(spare.chunks_exact_mut(width)) {
            window.along(from, to);
        }
        window.down(spare, cells, line, width);
    }
}

/// 256ths as a share from 0 to 1.
#[expect(clippy::cast_precision_loss, reason = "it is below 256")]
fn part(share: i32) -> f32 {
    share as f32 / 256.0
}

fn add_row(sums: &mut [[u32; 4]], row: &[u8], step: usize) {
    for (sum, pixels) in sums.iter_mut().zip(row.chunks(step * 4)) {
        for pixel in pixels.as_chunks::<4>().0 {
            for (sum, byte) in sum.iter_mut().zip(pixel) {
                *sum += u32::from(*byte);
            }
        }
    }
}

/// A number of bytes in 64ths, with room for what no screen can show.
#[expect(
    clippy::cast_possible_truncation,
    reason = "it is brought into the range first"
)]
pub(crate) fn to_fine(byte: f32) -> i16 {
    (byte * FINE).clamp(-32000.0, 32000.0) as i16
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

    fn along(&self, from: &[Cell], to: &mut [Cell]) {
        let last = from.len().saturating_sub(1);
        let at = |i: usize| one(from, i.min(last));
        let n = self.whole;
        let mut sum = [0.0; 4];
        for i in 0..=2 * n {
            add(&mut sum, &at(i.saturating_sub(n)), 1.0);
        }
        for (x, out) in to.iter_mut().enumerate() {
            let after = at(x + n + 1);
            *out = self.mean(&sum, &at(x.saturating_sub(n + 1)), &after);
            add(&mut sum, &after, 1.0);
            add(&mut sum, &at(x.saturating_sub(n)), -1.0);
        }
    }

    fn down(&self, from: &[Cell], to: &mut [Cell], sum: &mut Vec<Cell>, width: usize) {
        let last = (from.len() / width).saturating_sub(1);
        let row = |y: usize| line(from, y.min(last), width);
        let n = self.whole;
        sum.clear();
        sum.resize(width, [0.0; 4]);
        for i in 0..=2 * n {
            for (sum, cell) in sum.iter_mut().zip(row(i.saturating_sub(n))) {
                add(sum, cell, 1.0);
            }
        }
        for (y, out) in to.chunks_exact_mut(width).enumerate() {
            let before = row(y.saturating_sub(n + 1));
            let after = row(y + n + 1);
            let leaves = row(y.saturating_sub(n));
            let ends = before.iter().zip(after).zip(leaves);
            for ((sum, out), ((before, after), leaves)) in sum.iter_mut().zip(out).zip(ends) {
                *out = self.mean(sum, before, after);
                add(sum, after, 1.0);
                add(sum, leaves, -1.0);
            }
        }
    }

    /// The average where `sum` is what counts whole, and the ends count in part.
    #[inline]
    fn mean(&self, sum: &Cell, before: &Cell, after: &Cell) -> Cell {
        let [s0, s1, s2, s3] = *sum;
        let [b0, b1, b2, b3] = *before;
        let [a0, a1, a2, a3] = *after;
        let (part, share) = (self.part, self.share);
        [
            (s0 + (b0 + a0) * part) * share,
            (s1 + (b1 + a1) * part) * share,
            (s2 + (b2 + a2) * part) * share,
            (s3 + (b3 + a3) * part) * share,
        ]
    }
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

fn add(sum: &mut Cell, cell: &Cell, times: f32) {
    for (sum, c) in sum.iter_mut().zip(cell) {
        *sum += c * times;
    }
}
