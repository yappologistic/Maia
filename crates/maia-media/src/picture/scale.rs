//! Scaling by area: every pixel of the result is the average of what it covers.
//!
//! Rows go in one at a time, so a decoder that gives rows never needs the whole picture at its
//! full size in memory.

use crate::pixels::PIXEL;

/// The largest size with the shape of `size` that fits a square of `most`, never larger than it.
pub(crate) fn fit(size: [u32; 2], most: u32) -> [u32; 2] {
    let [width, height] = size.map(|side| side.max(1));
    if width <= most && height <= most {
        return [width, height];
    }
    let scale = f64::from(most) / f64::from(width.max(height));
    [width, height].map(|side| ((f64::from(side) * scale).round() as u32).max(1))
}

/// Which pixels of a line of the source each pixel of a line of the result is made of.
struct Spans {
    /// The first source pixel of each, and where its weights start.
    starts: Vec<(u32, u32)>,
    /// The weights of all, one after the other. Those of one pixel add up to one.
    weights: Vec<f32>,
}

impl Spans {
    /// `to` pixels made of `extent` source pixels, of which there are `whole` (the last one may
    /// be covered only partly).
    fn new(extent: f64, whole: usize, to: usize) -> Self {
        let step = extent / to as f64;
        let last = whole.saturating_sub(1);
        let mut spans = Self {
            starts: Vec::with_capacity(to + 1),
            weights: Vec::with_capacity(to * (step.ceil() as usize + 1)),
        };
        for index in 0..to {
            let first = if step >= 1.0 {
                spans.covered(index as f64 * step, (index + 1) as f64 * step, last)
            } else {
                spans.between((index as f64 + 0.5) * step - 0.5, last)
            };
            spans.starts.push((first.0 as u32, first.1 as u32));
        }
        spans.starts.push((0, spans.weights.len() as u32));
        spans
    }

    /// Shrinking: each source pixel counts by how much of it is covered.
    fn covered(&mut self, from: f64, to: f64, last: usize) -> (usize, usize) {
        let at = self.weights.len();
        let first = (from.floor() as usize).min(last);
        // Rounding may leave a sliver of the next pixel, which is not worth a visit.
        let end = ((to - 1e-6).ceil() as usize).clamp(first + 1, last + 1);
        let whole = (to.min(end as f64) - from).max(1e-9);
        self.weights.extend((first..end).map(|pixel| {
            let covered = to.min(pixel as f64 + 1.0) - from.max(pixel as f64);
            (covered.max(0.0) / whole) as f32
        }));
        (first, at)
    }

    /// Growing: between the two nearest.
    fn between(&mut self, centre: f64, last: usize) -> (usize, usize) {
        let at = self.weights.len();
        let centre = centre.clamp(0.0, last as f64);
        let first = (centre.floor() as usize).min(last);
        let share = (centre - first as f64) as f32;
        self.weights.push(1.0 - share);
        if first < last {
            self.weights.push(share);
        }
        (first, at)
    }

    /// Each pixel of the result: its first source pixel and the weights from there on.
    fn iter(&self) -> impl Iterator<Item = (usize, &[f32])> {
        self.starts
            .iter()
            .zip(self.starts.iter().skip(1))
            .map(|(&(first, at), &(_, end))| {
                let weights = self.weights.get(at as usize..end as usize);
                (first as usize, weights.unwrap_or_default())
            })
    }

    fn get(&self, index: usize) -> Option<(usize, &[f32])> {
        let (first, at) = *self.starts.get(index)?;
        let (_, end) = *self.starts.get(index + 1)?;
        let weights = self.weights.get(at as usize..end as usize)?;
        Some((first as usize, weights))
    }
}

/// A value as a byte, rounded, in the lowest bits. The sum with 1.5 × 2²³ leaves the whole
/// number there, which is quicker than a conversion that minds infinities and can be done for
/// several values at once.
#[inline]
pub(crate) fn to_byte(value: f32) -> u32 {
    let value = if value > 0.0 { value } else { 0.0 };
    let value = if value < 255.0 { value } else { 255.0 };
    (value + 12_582_912.0).to_bits() & 0xFF
}

/// One channel of a picture, with rows of `stride` bytes of which only `extent` pixels count.
pub(crate) struct Plane<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) stride: usize,
    /// How many pixels across and down the picture covers; the last one may be covered partly.
    pub(crate) extent: [f64; 2],
}

/// `plane` scaled to exactly `width` × `height`, rows without gaps.
pub(crate) fn plane(plane: &Plane<'_>, width: usize, height: usize) -> Vec<u8> {
    let [across, down] = plane
        .extent
        .map(|extent| (extent - 1e-6).ceil().max(1.0) as usize);
    let across = across.min(plane.stride.max(1));
    let rows = |index: usize| {
        let at = index * plane.stride;
        plane.bytes.get(at..at + across).unwrap_or_default()
    };
    let mut out = Vec::with_capacity(width * height);
    if (across, down) == (width, height) {
        for row in 0..height {
            out.extend_from_slice(rows(row));
        }
        out.resize(width * height, 0);
        return out;
    }
    let [wide, high] = plane.extent;
    let columns = Spans::new(wide, across, width);
    let lines = Spans::new(high, down, height);
    let mut sum = vec![0_f32; across];
    for (first, weights) in lines.iter() {
        sum.fill(0.0);
        for (row, &weight) in (first..).zip(weights) {
            for (sum, &value) in sum.iter_mut().zip(rows(row)) {
                *sum += f32::from(value) * weight;
            }
        }
        if (wide * 2.0 - width as f64).abs() < 1e-6 && across > 1 {
            double(&sum, width, &mut out);
            continue;
        }
        out.extend(columns.iter().map(|(first, weights)| {
            let covered = sum.get(first..).unwrap_or_default();
            to_byte(covered.iter().zip(weights).map(|(a, b)| a * b).sum()) as u8
        }));
    }
    out
}

/// Twice as many pixels, each three quarters of the nearest and a quarter of the next: what
/// growing between pixels comes to for colours stored at half the size, as most photos do.
fn double(row: &[f32], width: usize, out: &mut Vec<u8>) {
    let end = out.len() + width;
    out.extend(row.first().map(|&value| to_byte(value) as u8));
    let between = row.iter().zip(row.iter().skip(1)).flat_map(|(a, b)| {
        [
            to_byte(a * 0.75 + b * 0.25) as u8,
            to_byte(a * 0.25 + b * 0.75) as u8,
        ]
    });
    out.extend(between);
    out.extend(row.last().map(|&value| to_byte(value) as u8));
    out.truncate(end);
}

/// Shrinks RGBA rows as they come. Colours count by their alpha, so that what cannot be seen
/// does not darken the edges of what can.
pub(crate) struct Shrinker {
    columns: Spans,
    lines: Spans,
    sum: Vec<f32>,
    row: usize,
    line: usize,
    lines_out: usize,
    out: Vec<u8>,
}

impl Shrinker {
    /// From `from` to `to` pixels across and down; `to` is not the larger one on either side.
    pub(crate) fn new(from: [u32; 2], to: [u32; 2]) -> Self {
        let [wide, high] = from.map(|side| side as usize);
        let [width, height] = to.map(|side| side as usize);
        Self {
            columns: Spans::new(wide as f64, wide, width),
            lines: Spans::new(high as f64, high, height),
            sum: vec![0.0; wide * PIXEL],
            row: 0,
            line: 0,
            lines_out: height,
            out: Vec::with_capacity(width * height * PIXEL),
        }
    }

    /// The next row of the source.
    pub(crate) fn push(&mut self, rgba: &[u8]) {
        while let Some((first, weights)) = self.lines.get(self.line) {
            let Some(&weight) = self
                .row
                .checked_sub(first)
                .and_then(|index| weights.get(index))
            else {
                break;
            };
            let done = first + weights.len() == self.row + 1;
            add(&mut self.sum, rgba, weight);
            if !done {
                break;
            }
            self.finish_line();
            // The same row may reach into the next line of the result.
        }
        self.row += 1;
    }

    fn finish_line(&mut self) {
        let (pixels, _) = self.sum.as_chunks::<PIXEL>();
        for (first, weights) in self.columns.iter() {
            let covered = pixels.get(first..).unwrap_or_default();
            let mut sum = [0_f32; PIXEL];
            for (pixel, &weight) in covered.iter().zip(weights) {
                for (sum, value) in sum.iter_mut().zip(pixel) {
                    *sum += value * weight;
                }
            }
            let [red, green, blue, alpha] = sum;
            let pixel = if alpha < 0.5 {
                [0; PIXEL]
            } else {
                let colour = |value: f32| (value * 255.0 / alpha + 0.5) as u8;
                [
                    colour(red),
                    colour(green),
                    colour(blue),
                    (alpha + 0.5) as u8,
                ]
            };
            self.out.extend_from_slice(&pixel);
        }
        self.sum.fill(0.0);
        self.line += 1;
    }

    /// The result. Rows that never came are clear.
    pub(crate) fn finish(mut self) -> Vec<u8> {
        if self.line < self.lines_out && self.row > 0 {
            self.finish_line();
        }
        self.out.resize(self.out.capacity(), 0);
        self.out
    }
}

/// Adds `weight` times a row, its colours multiplied by their alpha.
fn add(sum: &mut [f32], rgba: &[u8], weight: f32) {
    let (sums, _) = sum.as_chunks_mut::<PIXEL>();
    let (pixels, _) = rgba.as_chunks::<PIXEL>();
    let share = weight / 255.0;
    for (sum, &[red, green, blue, alpha]) in sums.iter_mut().zip(pixels) {
        let seen = f32::from(alpha) * share;
        let add = [
            f32::from(red) * seen,
            f32::from(green) * seen,
            f32::from(blue) * seen,
            255.0 * seen,
        ];
        for (sum, add) in sum.iter_mut().zip(add) {
            *sum += add;
        }
    }
}

/// Takes a picture row by row, shrinking it on the way when it is larger than wanted.
pub(crate) enum Rows {
    /// Small enough as it is.
    Whole(Vec<u8>, [u32; 2]),
    /// To be made this size.
    Smaller(Box<Shrinker>, [u32; 2]),
}

impl Rows {
    /// For a picture of `size` that is to fit a square of `most`.
    pub(crate) fn new(size: [u32; 2], most: u32) -> Self {
        let to = fit(size, most);
        if to == size {
            let bytes = size[0] as usize * size[1] as usize * PIXEL;
            Self::Whole(Vec::with_capacity(bytes), size)
        } else {
            Self::Smaller(Box::new(Shrinker::new(size, to)), to)
        }
    }

    /// The next row from the top.
    pub(crate) fn push(&mut self, rgba: &[u8]) {
        match self {
            Self::Whole(out, _) => out.extend_from_slice(rgba),
            Self::Smaller(shrinker, _) => shrinker.push(rgba),
        }
    }

    /// The pixels and their size. Rows that never came are clear.
    pub(crate) fn finish(self) -> (Vec<u8>, [u32; 2]) {
        match self {
            Self::Whole(mut out, size) => {
                out.resize(size[0] as usize * size[1] as usize * PIXEL, 0);
                (out, size)
            }
            Self::Smaller(shrinker, size) => (shrinker.finish(), size),
        }
    }
}

/// `rgba` of `size` shrunk to fit a square of `most`.
pub(crate) fn shrink(rgba: Vec<u8>, size: [u32; 2], most: u32) -> (Vec<u8>, [u32; 2]) {
    if fit(size, most) == size {
        return (rgba, size);
    }
    let mut rows = Rows::new(size, most);
    for row in rgba.chunks_exact(size[0] as usize * PIXEL) {
        rows.push(row);
    }
    rows.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_made_to_fit_and_never_grows() {
        assert_eq!(fit([4000, 3000], 256), [256, 192]);
        assert_eq!(fit([3000, 4000], 256), [192, 256]);
        assert_eq!(fit([100, 50], 256), [100, 50]);
        assert_eq!(fit([10_000, 1], 100), [100, 1]);
        assert_eq!(fit([0, 7], 100), [1, 7]);
    }

    #[test]
    fn a_pixel_is_the_average_of_what_it_covers() {
        // Three pixels into two: the middle one is shared.
        let row = [0, 0, 0, 255, 90, 90, 90, 255, 255, 255, 255, 255];
        let (out, size) = shrink(row.to_vec(), [3, 1], 2);
        assert_eq!(size, [2, 1]);
        assert_eq!(out, [30, 30, 30, 255, 200, 200, 200, 255]);
    }

    #[test]
    fn what_is_clear_does_not_darken_its_neighbour() {
        let two = [250, 10, 20, 255, 0, 0, 0, 0];
        let (out, _) = shrink(two.to_vec(), [2, 1], 1);
        assert_eq!(out, [250, 10, 20, 128]);
        assert_eq!(shrink([9, 9, 9, 0].repeat(4), [2, 2], 1).0, [0; 4]);
    }

    #[test]
    fn every_row_counts_once() {
        // A white picture stays white at any size, which fails when weights do not add up.
        for (from, to) in [
            ([97, 61], 13),
            ([640, 480], 255),
            ([7, 900], 64),
            ([5, 5], 4),
        ] {
            let white = vec![255; from[0] as usize * from[1] as usize * PIXEL];
            let (out, size) = shrink(white, from, to);
            assert_eq!(out.len(), size[0] as usize * size[1] as usize * PIXEL);
            assert!(out.iter().all(|&byte| byte == 255), "{from:?} to {to}");
        }
    }

    #[test]
    fn a_plane_grows_between_its_pixels_and_shrinks_by_area() {
        let two = Plane {
            bytes: &[0, 200],
            stride: 2,
            extent: [2.0, 1.0],
        };
        assert_eq!(plane(&two, 4, 1), [0, 50, 150, 200]);
        assert_eq!(plane(&two, 1, 1), [100]);
        // Only half of the last column belongs to the picture.
        let part = Plane {
            bytes: &[30, 90, 1, 30, 90, 1],
            stride: 3,
            extent: [1.5, 2.0],
        };
        assert_eq!(plane(&part, 1, 1), [50]);
    }
}
