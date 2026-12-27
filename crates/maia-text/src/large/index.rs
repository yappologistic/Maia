//! Which lines are where in a file, without remembering each.

use std::ops::ControlFlow;
use std::sync::Mutex;

use maia_base::Wake;
use maia_base::work::{Cancel, lock};

use super::scan::{self, Piece};
use crate::encoding::Encoding;

/// Blocks that are told apart in the largest of files, eight bytes each.
const MOST_BLOCKS: u64 = 1 << 16;
/// A block is no smaller than this. Finding a line in one takes no time.
const LEAST: u64 = 64 << 10;

/// How many lines end before each block of a file.
///
/// It takes half a megabyte for the largest file, and a line is found with one look at it and one
/// at a block.
#[derive(Debug, Default)]
pub(super) struct Index {
    /// Grows from the start of the file while it is gone through.
    before: Vec<u64>,
    /// Line ends seen so far.
    ends: u64,
    /// Bytes gone through.
    seen: u64,
    size: u64,
    /// The last line has no end.
    is_open: bool,
}

/// Bytes of a block in a file of `size` bytes.
pub(super) fn block_of(size: u64) -> u64 {
    LEAST.max(size.div_ceil(MOST_BLOCKS).next_power_of_two())
}

impl Index {
    pub(super) fn new(size: u64) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    /// Goes through the file. For a worker.
    pub(super) fn build(
        index: &Mutex<Self>,
        file: &std::fs::File,
        encoding: Encoding,
        (cancel, wake): (&Cancel, &Wake),
    ) {
        let size = lock(index).size;
        let block = block_of(size);
        let unit = encoding.unit();
        let look = |piece: Piece<'_>| {
            let bytes = piece.bytes.get(..piece.own).unwrap_or_default();
            let count = |block: &[u8]| match unit {
                1 => memchr::memchr_iter(b'\n', block).count() as u64,
                _ => encoding.line_ends(block).count() as u64,
            };
            let counts: Vec<u64> = bytes.chunks(block as usize).map(count).collect();
            let last = bytes.get(bytes.len().saturating_sub(unit)..);
            let is_open = last.is_some_and(|last| encoding.line_ends(last).next().is_none());
            (counts, is_open)
        };
        let take = |(counts, is_open): (Vec<u64>, bool), seen: u64| {
            let mut index = lock(index);
            for count in counts {
                let ends = index.ends;
                index.before.push(ends);
                index.ends += count;
            }
            index.seen = seen;
            index.is_open = is_open;
            drop(index);
            wake.wake();
            ControlFlow::Continue(())
        };
        scan::run(file, size, (block, 0), cancel, look, take);
    }

    /// Lines known so far, and whether that is all of them.
    pub(super) fn lines(&self) -> (u64, bool) {
        let is_done = self.seen >= self.size;
        (self.ends + u64::from(is_done && self.is_open), is_done)
    }

    /// The part of the file gone through, from 0 to 1.
    pub(super) fn progress(&self) -> f32 {
        if self.size == 0 {
            return 1.0;
        }
        (self.seen as f64 / self.size as f64) as f32
    }

    /// The block that line `line` begins in, and how many lines begin in the file before it. A
    /// line begins where the one before it ends.
    pub(super) fn block_with(&self, line: u64) -> Option<(u64, u64)> {
        if line >= self.lines().0 {
            return None;
        }
        // The first block with as many ends before it holds none of the one we want.
        let after = self.before.partition_point(|&before| before < line);
        let block = after.saturating_sub(1);
        self.begin_before(block as u64)
            .map(|before| (block as u64, before))
    }

    /// Lines that begin before a block.
    pub(super) fn begin_before(&self, block: u64) -> Option<u64> {
        let before = *self.before.get(block as usize)?;
        Some(before + u64::from(block > 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_stays_small() {
        for size in [
            0,
            1,
            LEAST * MOST_BLOCKS,
            LEAST * MOST_BLOCKS + 1,
            1 << 42,
            u64::MAX / 4,
        ] {
            let block = block_of(size);
            assert!(
                block >= LEAST && size.div_ceil(block) <= MOST_BLOCKS,
                "{size}"
            );
        }
    }
}
