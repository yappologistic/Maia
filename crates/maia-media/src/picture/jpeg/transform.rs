//! From frequencies to pixels, at the full size, a half, a quarter or an eighth.
//!
//! A block of 8 × 8 frequencies whose higher ones are left out gives the same picture at a
//! smaller size, for less work than making it large and averaging it.

use std::f32::consts::{FRAC_1_SQRT_2, SQRT_2};

use crate::picture::scale::to_byte;

/// Where each of the frequencies, as the file lists them, belongs in the block.
pub(super) const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// How far a block is scaled down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Side {
    One,
    Two,
    Four,
    Eight,
}

impl Side {
    /// From the smallest.
    pub(super) const ALL: [Self; 4] = [Self::One, Self::Two, Self::Four, Self::Eight];

    /// Pixels of a block on each side.
    pub(super) fn pixels(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
            Self::Eight => 8,
        }
    }
}

/// What to multiply each frequency with, in the order of the block: the file's own steps and
/// the factors the transform of this side leaves out.
pub(super) fn factors(steps: &[u16; 64], side: Side) -> [f32; 64] {
    let mut out = [0.0; 64];
    for (&at, &step) in ZIGZAG.iter().zip(steps) {
        let (row, column) = (at >> 3, at & 7);
        let factor = f32::from(step) * line_factor(row, side) * line_factor(column, side);
        if let Some(out) = out.get_mut(usize::from(at)) {
            *out = factor;
        }
    }
    out
}

fn line_factor(index: u8, side: Side) -> f32 {
    let level = 1.0 / 8.0_f32.sqrt();
    match (index, side) {
        (0, _) => level,
        // The eight-point transform works on values scaled by the cosines they share.
        (index, Side::Eight) => {
            let angle = f32::from(index) * std::f32::consts::PI / 16.0;
            level * angle.cos() * SQRT_2
        }
        _ => 0.5,
    }
}

type Line = [f32; 8];

/// A value around zero as a byte around grey.
#[inline]
fn byte(value: f32) -> u8 {
    to_byte(value + 128.0) as u8
}

/// A block that is one flat colour.
pub(super) fn flat(level: i16, factor: f32) -> u8 {
    byte(f32::from(level) * factor)
}

/// Writes `block` as pixels to `out`, whose rows are `stride` apart.
pub(super) fn write(
    block: &[i16; 64],
    factors: &[f32; 64],
    side: Side,
    out: &mut [u8],
    stride: usize,
) {
    match side {
        Side::One => {
            if let Some(out) = out.first_mut() {
                *out = flat(block[0], factors[0]);
            }
        }
        Side::Two => two(block, factors, out, stride),
        Side::Four => four(block, factors, out, stride),
        Side::Eight => eight(block, factors, out, stride),
    }
}

fn two(block: &[i16; 64], factors: &[f32; 64], out: &mut [u8], stride: usize) {
    let level = f32::from(block[0]) * factors[0];
    let across = f32::from(block[1]) * factors[1] * FRAC_1_SQRT_2;
    let down = f32::from(block[8]) * factors[8] * FRAC_1_SQRT_2;
    let both = f32::from(block[9]) * factors[9] * 0.5;
    let rows = [
        [level + across + down + both, level - across + down - both],
        [level + across - down - both, level - across - down + both],
    ];
    for (row, out) in rows.iter().zip(out.chunks_mut(stride.max(2))) {
        for (out, &value) in out.iter_mut().zip(row) {
            *out = byte(value);
        }
    }
}

fn four(block: &[i16; 64], factors: &[f32; 64], out: &mut [u8], stride: usize) {
    let mut lines = [[0.0_f32; 4]; 4];
    let rows = block
        .as_chunks::<8>()
        .0
        .iter()
        .zip(factors.as_chunks::<8>().0);
    for (line, (row, factors)) in lines.iter_mut().zip(rows) {
        for (value, (&level, &factor)) in line.iter_mut().zip(row.iter().zip(factors)) {
            *value = f32::from(level) * factor;
        }
    }
    let lines = turn4(&pass4(&lines));
    let lines = turn4(&pass4(&lines));
    for (line, out) in lines.iter().zip(out.chunks_mut(stride.max(4))) {
        if let Some(out) = out.first_chunk_mut::<4>() {
            *out = line.map(byte);
        }
    }
}

/// The transform down each of four columns.
#[expect(
    clippy::indexing_slicing,
    reason = "all lengths are in the types, and no index reaches them"
)]
fn pass4(lines: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    // The cosines of a quarter and three quarters of a right angle.
    const HIGH: f32 = 0.923_879_5;
    const LOW: f32 = 0.382_683_43;
    let [a, b, c, d] = lines;
    let mut out = [[0.0; 4]; 4];
    for column in 0..4 {
        let turn = c[column] * FRAC_1_SQRT_2;
        let (outer, inner) = (a[column] + turn, a[column] - turn);
        let wide = b[column] * HIGH + d[column] * LOW;
        let narrow = b[column] * LOW - d[column] * HIGH;
        out[0][column] = outer + wide;
        out[1][column] = inner + narrow;
        out[2][column] = inner - narrow;
        out[3][column] = outer - wide;
    }
    out
}

#[expect(
    clippy::indexing_slicing,
    reason = "all lengths are in the types, and no index reaches them"
)]
fn turn4(lines: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for (row, line) in lines.iter().enumerate() {
        for (out, &value) in out.iter_mut().zip(line) {
            out[row] = value;
        }
    }
    out
}

fn eight(block: &[i16; 64], factors: &[f32; 64], out: &mut [u8], stride: usize) {
    let mut lines = [[0.0_f32; 8]; 8];
    let rows = block
        .as_chunks::<8>()
        .0
        .iter()
        .zip(factors.as_chunks::<8>().0);
    for (line, (row, factors)) in lines.iter_mut().zip(rows) {
        for ((value, &level), &factor) in line.iter_mut().zip(row).zip(factors) {
            *value = f32::from(level) * factor;
        }
    }
    let lines = turn8(&pass8(&lines));
    let lines = turn8(&pass8(&lines));
    for (line, out) in lines.iter().zip(out.chunks_mut(stride.max(8))) {
        if let Some(out) = out.first_chunk_mut::<8>() {
            *out = line.map(byte);
        }
    }
}

#[expect(
    clippy::indexing_slicing,
    reason = "all lengths are in the types, and no index reaches them"
)]
fn turn8(lines: &[Line; 8]) -> [Line; 8] {
    let mut out = [[0.0; 8]; 8];
    for (row, line) in lines.iter().enumerate() {
        for (out, &value) in out.iter_mut().zip(line) {
            out[row] = value;
        }
    }
    out
}

fn both(a: &Line, b: &Line, with: impl Fn(f32, f32) -> f32) -> Line {
    let mut out = [0.0; 8];
    for ((out, &a), &b) in out.iter_mut().zip(a).zip(b) {
        *out = with(a, b);
    }
    out
}

fn sum(a: &Line, b: &Line) -> Line {
    both(a, b, |a, b| a + b)
}

fn difference(a: &Line, b: &Line) -> Line {
    both(a, b, |a, b| a - b)
}

/// The transform down each of eight columns, by the method of Arai, Agui and Nakajima: five
/// multiplications, the others being in the factors.
fn pass8(lines: &[Line; 8]) -> [Line; 8] {
    // Twice the cosines of an eighth of a turn, and sums of its half.
    const SHARED: f32 = 1.847_759_1;
    const NARROW: f32 = 1.082_392_2;
    const WIDE: f32 = 2.613_126;
    let [l0, l1, l2, l3, l4, l5, l6, l7] = lines;

    let (level, lean) = (sum(l0, l4), difference(l0, l4));
    let near = sum(l2, l6);
    let far = both(l2, l6, |a, b| a - b).map(|value| value * SQRT_2);
    let far = difference(&far, &near);
    let even = [
        sum(&level, &near),
        sum(&lean, &far),
        difference(&lean, &far),
        difference(&level, &near),
    ];

    let (z13, z10) = (sum(l5, l3), difference(l5, l3));
    let (z11, z12) = (sum(l1, l7), difference(l1, l7));
    let odd7 = sum(&z11, &z13);
    let middle = both(&z11, &z13, |a, b| (a - b) * SQRT_2);
    let z5 = both(&z10, &z12, |a, b| (a + b) * SHARED);
    let odd6 = both(&z5, &z10, |z5, z10| z5 - z10 * WIDE);
    let odd6 = difference(&odd6, &odd7);
    let odd5 = difference(&middle, &odd6);
    let odd4 = both(&z5, &z12, |z5, z12| z5 - z12 * NARROW);
    let odd4 = difference(&odd4, &odd5);

    let [e0, e1, e2, e3] = &even;
    [
        sum(e0, &odd7),
        sum(e1, &odd6),
        sum(e2, &odd5),
        sum(e3, &odd4),
        difference(e3, &odd4),
        difference(e2, &odd5),
        difference(e1, &odd6),
        difference(e0, &odd7),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition, slowly: the first `side` × `side` frequencies as `side` × `side` pixels.
    fn by_definition(block: &[i16; 64], side: usize) -> Vec<f64> {
        let factor = |index: usize| if index == 0 { 1.0 / 8_f64.sqrt() } else { 0.5 };
        let mut out = vec![];
        for y in 0..side {
            for x in 0..side {
                let mut sum = 0.0;
                for v in 0..side {
                    for u in 0..side {
                        let wave = |at: usize, k: usize| {
                            ((2 * at + 1) as f64 * k as f64 * std::f64::consts::PI
                                / (2 * side) as f64)
                                .cos()
                        };
                        sum += f64::from(block[v * 8 + u])
                            * factor(u)
                            * factor(v)
                            * wave(x, u)
                            * wave(y, v);
                    }
                }
                out.push((sum + 128.0).clamp(0.0, 255.0));
            }
        }
        out
    }

    #[test]
    fn every_side_is_the_transform_it_says() {
        let mut seed = 7_u32;
        let mut next = |most: i32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as i32 % (2 * most + 1) - most
        };
        for _ in 0..200 {
            let mut block = [0_i16; 64];
            block[0] = next(900) as i16;
            for (at, value) in block.iter_mut().enumerate().skip(1) {
                *value = next(300 / (1 + at as i32)) as i16;
            }
            for side in Side::ALL {
                let pixels = side.pixels();
                let mut out = vec![0; pixels * pixels];
                let factors = factors(&[1; 64], side);
                write(&block, &factors, side, &mut out, pixels);
                for (&got, want) in out.iter().zip(by_definition(&block, pixels)) {
                    assert!(
                        (f64::from(got) - want).abs() <= 0.6,
                        "{side:?}: {got} {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn values_out_of_range_stop_at_black_and_white() {
        assert_eq!(
            [-1e9, -128.4, 0.0, 126.6, 1e9].map(byte),
            [0, 0, 128, 255, 255]
        );
    }
}
