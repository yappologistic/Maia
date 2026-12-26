//! Huffman codes, the short ones found in one look.

use super::bits::{Bits, extend};

/// Codes up to this long are looked up; longer ones are rare.
const SHORT: u32 = 10;
const SHORT_CODES: usize = 1 << SHORT;

/// How many bits are looked at together when a block is only read over.
const AHEAD: u32 = 12;
const RUNS: usize = 1 << AHEAD;

/// Several codes and the numbers behind them, small enough that a table of them stays near:
/// four bits for how many bits they take, one for whether they end the block, and above them
/// how many places of the block they fill.
#[derive(Clone, Copy, Default)]
pub(super) struct Run(u16);

impl Run {
    pub(super) fn bits(self) -> u32 {
        u32::from(self.0 & 15)
    }

    pub(super) fn ends(self) -> bool {
        self.0 & 16 != 0
    }

    pub(super) fn places(self) -> usize {
        usize::from(self.0 >> 5)
    }
}

/// One table of codes.
pub(super) struct Huffman {
    /// By the next bits: the symbol, and above it how long its code is. Zero for longer codes.
    symbols: [u16; SHORT_CODES],
    /// By the next bits, when the code and the number behind it both fit: how many bits they
    /// take, the zeros before the number, and the number itself. Zero otherwise.
    numbers: [u32; SHORT_CODES],
    /// By the next bits: all codes that are whole in them, taken together.
    runs: [Run; RUNS],
    /// By length: the first 16 bits that are too high for a code of that length.
    ends: [u32; 17],
    /// By length: what to add to a code for its place among the values.
    places: [i32; 17],
    values: [u8; 256],
}

impl Huffman {
    /// From how many codes there are of each length and their values in order. `None` when
    /// there are more codes than bits for them.
    pub(super) fn new(counts: &[u8; 16], listed: &[u8]) -> Option<Box<Self>> {
        let mut table = Box::new(Self {
            symbols: [0; SHORT_CODES],
            numbers: [0; SHORT_CODES],
            runs: [Run::default(); RUNS],
            ends: [0; 17],
            places: [0; 17],
            values: [0; 256],
        });
        for (value, &listed) in table.values.iter_mut().zip(listed) {
            *value = listed;
        }
        let mut code = 0_u32;
        let mut place = 0_usize;
        for (length, &count) in (1_u32..).zip(counts) {
            *table.places.get_mut(length as usize)? = place as i32 - code as i32;
            for _ in 0..count {
                let value = *listed.get(place)?;
                if length <= SHORT {
                    table.set(code, length, value)?;
                }
                code += 1;
                place += 1;
            }
            if code > 1 << length {
                return None;
            }
            *table.ends.get_mut(length as usize)? = code << (16 - length);
            code <<= 1;
        }
        table.join_runs();
        Some(table)
    }

    /// Finds what each of the next bits hold as a whole, for reading over them.
    fn join_runs(&mut self) {
        for (start, run) in (0_u32..).zip(&mut self.runs) {
            let (mut taken, mut places, mut ends) = (0, 0, false);
            while !ends {
                let left = start << taken & (RUNS as u32 - 1);
                let found = self.symbols.get((left >> (AHEAD - SHORT)) as usize);
                let found = found.copied().unwrap_or(0);
                let (length, symbol) = (u32::from(found >> 8), found & 0xFF);
                let size = u32::from(symbol & 15);
                if found == 0 || taken + length + size > AHEAD {
                    break;
                }
                taken += length + size;
                ends = size == 0 && symbol != 0xF0;
                if !ends {
                    places += (symbol >> 4) + 1;
                }
            }
            *run = Run(taken as u16 | u16::from(ends) << 4 | places << 5);
        }
    }

    /// The codes that are whole in the next bits, when a block has room for them all in the
    /// `room` places it still has.
    #[inline]
    pub(super) fn run(&self, bits: &Bits<'_>, room: usize) -> Option<Run> {
        let run = *self.runs.get(usize::from(bits.peek() >> (16 - AHEAD)))?;
        // A block without room for more ends by itself: what follows is the next one's.
        let fits = run.places() + usize::from(run.ends()) <= room;
        (run.bits() > 0 && fits).then_some(run)
    }

    fn set(&mut self, code: u32, length: u32, value: u8) -> Option<()> {
        let free = SHORT - length;
        let size = u32::from(value & 15);
        let first = (code << free) as usize;
        let range = first..first + (1 << free);
        self.symbols
            .get_mut(range.clone())?
            .fill(u16::from(value) | (length as u16) << 8);
        if size > 0 && length + size <= SHORT {
            for (bits, number) in self.numbers.get_mut(range)?.iter_mut().enumerate() {
                let written = bits as u32 >> (free - size) & ((1 << size) - 1);
                let zeros = u32::from(value >> 4);
                *number = (extend(written, size) as u32) << 16 | zeros << 8 | (length + size);
            }
        }
        Some(())
    }

    /// The next symbol. Zero for bits that are no code.
    #[inline]
    pub(super) fn symbol(&self, bits: &mut Bits<'_>) -> u8 {
        let next = bits.peek();
        let short = self.symbols.get(usize::from(next >> (16 - SHORT)));
        match short {
            Some(&found) if found != 0 => {
                bits.skip(u32::from(found >> 8));
                found as u8
            }
            _ => self.long(bits, u32::from(next)),
        }
    }

    #[cold]
    fn long(&self, bits: &mut Bits<'_>, next: u32) -> u8 {
        let codes = self.ends.iter().zip(&self.places).enumerate();
        for (length, (&end, &place)) in codes.skip(SHORT as usize + 1) {
            if next < end {
                bits.skip(length as u32);
                let at = (next >> (16 - length)) as i32 + place;
                return self.values.get(at as usize).copied().unwrap_or(0);
            }
        }
        bits.skip(16);
        0
    }

    /// The zeros and the number that come next, when one look is enough: its bits, the zeros
    /// before it and the number.
    #[inline]
    pub(super) fn number(&self, bits: &Bits<'_>) -> Option<(u32, usize, i16)> {
        let found = *self.numbers.get(usize::from(bits.peek() >> (16 - SHORT)))?;
        (found != 0).then_some((
            found & 0xFF,
            (found >> 8 & 0xFF) as usize,
            (found >> 16) as i16,
        ))
    }
}
