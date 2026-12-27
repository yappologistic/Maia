//! The parts of a file that are shown now, read on a thread.

use std::collections::VecDeque;
use std::fs::File;
use std::sync::Arc;

use super::scan::read_at;

/// Bytes kept of a line. The rest is skipped: a file with everything on one line stays quick.
pub(super) const LONGEST: usize = 4000;
/// Bytes of a file that are held at a time.
const HELD: u64 = 4 << 20;
/// However large they are: what is shown, and what comes before and after.
const LEAST_HELD: u64 = 4;

/// Some of a file, with the start of the next block, for the line that runs into it.
#[derive(Debug)]
pub(super) struct Block {
    pub(super) number: u64,
    pub(super) bytes: Vec<u8>,
    /// Where lines begin in it.
    pub(super) starts: Vec<u32>,
}

/// Blocks that were read, and those that are to be.
#[derive(Debug, Default)]
pub(super) struct Blocks {
    /// The ones used last are at the end.
    pub(super) held: VecDeque<Arc<Block>>,
    wanted: VecDeque<u64>,
    /// A thread is reading.
    pub(super) is_reading: bool,
}

/// How many blocks of `size` bytes are held.
pub(super) fn most_held(size: u64) -> usize {
    (HELD / size.max(1)).max(LEAST_HELD) as usize
}

impl Blocks {
    pub(super) fn get(&self, number: u64) -> Option<&Arc<Block>> {
        self.held.iter().find(|block| block.number == number)
    }

    /// These are wanted now, and no others. `true` when any has to be read.
    pub(super) fn want(&mut self, numbers: &[u64]) -> bool {
        for &number in numbers {
            if let Some(at) = self.held.iter().position(|block| block.number == number)
                && let Some(block) = self.held.remove(at)
            {
                self.held.push_back(block);
            }
        }
        let missing = numbers.iter().copied();
        self.wanted = missing
            .filter(|&number| self.get(number).is_none())
            .collect();
        !self.wanted.is_empty()
    }

    pub(super) fn next(&mut self) -> Option<u64> {
        let next = self.wanted.front().copied();
        self.is_reading = next.is_some();
        next
    }

    pub(super) fn add(&mut self, block: Block, most: usize) {
        self.wanted.retain(|&number| number != block.number);
        while self.held.len() >= most {
            self.held.pop_front();
        }
        self.held.push_back(Arc::new(block));
    }
}

impl Block {
    /// Reads block `number` of a file that is divided into blocks of `size` bytes.
    pub(super) fn read(file: &File, number: u64, size: u64) -> Self {
        let mut bytes = vec![0; size as usize + LONGEST];
        let length = read_at(file, &mut bytes, number * size);
        bytes.truncate(length);
        Self {
            number,
            bytes,
            starts: Vec::new(),
        }
    }
}
