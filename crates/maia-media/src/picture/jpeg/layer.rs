//! One colour of the picture while it is read.

use super::head::{Component, Frame};
use super::transform::{self, Side};

/// A colour's pixels, and its frequencies when they come in several scans.
pub(super) struct Layer {
    pub(super) part: Component,
    /// Its own blocks across and down, without what fills up the last units.
    pub(super) blocks: [u32; 2],
    /// Blocks across with it.
    across: u32,
    pub(super) side: Side,
    pub(super) stride: usize,
    pub(super) pixels: Vec<u8>,
    pub(super) factors: Option<Box<[f32; 64]>>,
    /// The level of the block before.
    pub(super) level: i32,
    /// Frequencies kept until the last scan: all of a block's or only its level.
    stored: Vec<i16>,
    kept: usize,
    /// How many of its pixels the picture covers.
    pub(super) extent: [f64; 2],
}

/// How many pixels across and down a colour has at its full size, and the scale to read it at.
pub(super) fn extent(frame: &Frame, part: &Component, target: [u32; 2]) -> ([f64; 2], Side) {
    let most = |of: fn(&Component) -> u32| frame.components.iter().map(of).max().unwrap_or(1);
    let own = |size: u32, of: u32, most: u32| f64::from(size * of) / f64::from(most);
    let whole = [
        own(frame.width, part.across, most(|part| part.across)),
        own(frame.height, part.down, most(|part| part.down)),
    ];
    (whole, super::side(whole, target))
}

impl Layer {
    /// A colour of a picture that is to be `target` pixels across and down.
    pub(super) fn new(frame: &Frame, part: Component, units: [u32; 2], target: [u32; 2]) -> Self {
        let (whole, side) = extent(frame, &part, target);
        let (across, down) = (units[0] * part.across, units[1] * part.down);
        let stride = across as usize * side.pixels();
        let kept = if side == Side::One { 1 } else { 64 };
        let blocks = across as usize * down as usize;
        Self {
            part,
            blocks: whole.map(|size| (size / 8.0).ceil() as u32),
            across,
            side,
            stride,
            // Grey where nothing comes.
            pixels: vec![128; stride * down as usize * side.pixels()],
            factors: None,
            level: 0,
            stored: vec![0; if frame.progressive { blocks * kept } else { 0 }],
            kept,
            extent: whole.map(|size| size * side.pixels() as f64 / 8.0),
        }
    }

    /// The frequencies kept for a block.
    #[inline]
    pub(super) fn stored(&mut self, at: [u32; 2]) -> Option<&mut [i16]> {
        let start = (at[1] as usize * self.across as usize + at[0] as usize) * self.kept;
        self.stored.get_mut(start..start + self.kept)
    }

    fn start(&self, at: [u32; 2]) -> usize {
        (at[1] as usize * self.stride + at[0] as usize) * self.side.pixels()
    }

    /// Writes the one pixel that a block becomes at an eighth.
    #[inline]
    pub(super) fn write_pixel(&mut self, at: [u32; 2], level: i16) {
        let Some(&[factor, ..]) = self.factors.as_deref() else {
            return;
        };
        let at = at[1] as usize * self.stride + at[0] as usize;
        if let Some(pixel) = self.pixels.get_mut(at) {
            *pixel = transform::flat(level, factor);
        }
    }

    /// Writes a block of one level.
    pub(super) fn write_flat(&mut self, at: [u32; 2], level: i16) {
        let Some(&[factor, ..]) = self.factors.as_deref() else {
            return;
        };
        let value = transform::flat(level, factor);
        let (start, side) = (self.start(at), self.side.pixels());
        let rows = self.pixels.get_mut(start..).unwrap_or_default();
        for row in rows.chunks_mut(self.stride).take(side) {
            row.iter_mut().take(side).for_each(|pixel| *pixel = value);
        }
    }

    /// Writes a block.
    pub(super) fn write(&mut self, at: [u32; 2], block: &[i16; 64]) {
        let start = self.start(at);
        let (Some(factors), Some(out)) = (&self.factors, self.pixels.get_mut(start..)) else {
            return;
        };
        transform::write(block, factors, self.side, out, self.stride);
    }

    /// Turns the frequencies kept into pixels, once all scans are read.
    pub(super) fn finish(&mut self) {
        let stored = std::mem::take(&mut self.stored);
        if stored.is_empty() {
            return;
        }
        for (index, block) in (0_u32..).zip(stored.chunks_exact(self.kept)) {
            let at = [index % self.across, index / self.across];
            match block.first_chunk::<64>() {
                Some(block) if block.iter().skip(1).any(|&value| value != 0) => {
                    self.write(at, block);
                }
                _ => self.write_flat(at, block.first().copied().unwrap_or(0)),
            }
        }
    }
}
