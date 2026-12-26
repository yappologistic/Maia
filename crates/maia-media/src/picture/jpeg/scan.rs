//! Reading the coded blocks of a scan.

use super::bits::Bits;
use super::head::{Scan, Tables};
use super::huffman::Huffman;
use super::layer::Layer;
use super::transform::{Side, ZIGZAG};

/// What a scan brings to each block it visits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// Everything at once.
    Whole,
    /// The levels, without their last bits.
    Levels,
    /// One more bit of the levels.
    FinerLevels,
    /// Some frequencies, without their last bits.
    Details,
    /// One more bit of some frequencies.
    FinerDetails,
}

/// How a block's codes are read in one part of a scan.
struct Codes<'a> {
    pass: Pass,
    first: usize,
    last: usize,
    shift: u32,
    levels: Option<&'a Huffman>,
    details: Option<&'a Huffman>,
}

impl<'a> Codes<'a> {
    /// Those of a part of `scan` that uses the tables with these numbers. `None` when one that is
    /// needed is not there.
    fn of(scan: &Scan, pass: Pass, tables: &'a Tables, levels: u8, details: u8) -> Option<Self> {
        let table = |tables: &'a [Option<Box<Huffman>>], number: u8| {
            let table = tables.get(usize::from(number));
            table.and_then(Option::as_deref)
        };
        let codes = Self {
            pass,
            first: usize::from(scan.first),
            last: usize::from(scan.last),
            shift: u32::from(scan.shift),
            levels: table(&tables.levels, levels),
            details: table(&tables.details, details),
        };
        let has_all = match pass {
            Pass::Whole => codes.levels.is_some() && codes.details.is_some(),
            Pass::Levels => codes.levels.is_some(),
            Pass::FinerLevels => true,
            Pass::Details | Pass::FinerDetails => codes.details.is_some(),
        };
        has_all.then_some(codes)
    }
}

/// Reads `scan` into `layers`. It stops quietly where the file ends: what came is shown.
pub(super) fn read(
    bits: &mut Bits<'_>,
    scan: &Scan,
    progressive: bool,
    tables: &Tables,
    layers: &mut [Layer],
    units: [u32; 2],
) {
    let pass = match (progressive, scan.first, scan.refines) {
        (false, ..) => Pass::Whole,
        (true, 0, 0) => Pass::Levels,
        (true, 0, _) => Pass::FinerLevels,
        (true, _, 0) => Pass::Details,
        (true, ..) => Pass::FinerDetails,
    };
    let codes = scan.parts.iter().map(|&(layer, levels, details)| {
        let codes = Codes::of(scan, pass, tables, levels, details)?;
        Some((layer, codes))
    });
    let Some(codes) = codes.collect::<Option<Vec<_>>>() else {
        return;
    };
    // A scan of one colour goes through its own blocks; one of several goes unit by unit.
    let alone = match &*codes {
        [(layer, _)] => layers.get(*layer).map(|layer| layer.blocks),
        _ => None,
    };
    let [wide, high] = alone.unwrap_or(units);
    let mut blank = 0_u32;
    let mut until_restart = tables.restart;
    let mut lost = false;
    for unit in (0..high).flat_map(|down| (0..wide).map(move |across| [across, down])) {
        if tables.restart > 0 {
            if until_restart == 0 {
                if !bits.restart() {
                    return;
                }
                for layer in layers.iter_mut() {
                    layer.level = 0;
                }
                (blank, until_restart, lost) = (0, tables.restart, false);
            }
            until_restart -= 1;
        }
        if lost {
            continue;
        }
        if visit(bits, &codes, layers, unit, &mut blank).is_none() {
            return;
        }
        if bits.exhausted() {
            if tables.restart == 0 {
                return;
            }
            // The next restart may find the way again.
            lost = true;
        }
    }
}

/// Reads what the scan has for the unit at `at`, or for the one block when it is of one colour.
/// `None` when it names a layer that is not there.
#[inline]
fn visit(
    bits: &mut Bits<'_>,
    codes: &[(usize, Codes<'_>)],
    layers: &mut [Layer],
    at: [u32; 2],
    blank: &mut u32,
) -> Option<()> {
    let [across, down] = at;
    for (layer, each) in codes {
        let layer = layers.get_mut(*layer)?;
        let part = layer.part;
        if codes.len() == 1 {
            each.visit(bits, layer, at, blank);
            continue;
        }
        for line in 0..part.down {
            for column in 0..part.across {
                let at = [across * part.across + column, down * part.down + line];
                each.visit(bits, layer, at, blank);
            }
        }
    }
    Some(())
}

impl Codes<'_> {
    /// Reads what the scan has for the block at `at`. `blank` counts the blocks still to come
    /// that have nothing new.
    #[inline]
    fn visit(&self, bits: &mut Bits<'_>, layer: &mut Layer, at: [u32; 2], blank: &mut u32) {
        match self.pass {
            Pass::Whole => self.whole(bits, layer, at),
            Pass::Levels => {
                if let Some(level) = self.level(bits, layer)
                    && let Some(place) = layer.stored(at).and_then(<[i16]>::first_mut)
                {
                    *place = (level << self.shift) as i16;
                }
            }
            Pass::FinerLevels => {
                if bits.bit()
                    && let Some(place) = layer.stored(at).and_then(<[i16]>::first_mut)
                {
                    *place |= 1 << self.shift;
                }
            }
            Pass::Details | Pass::FinerDetails => {
                let Some(codes) = self.details else { return };
                let Some(block) = layer.stored(at).and_then(<[i16]>::first_chunk_mut::<64>) else {
                    return;
                };
                if self.pass == Pass::Details {
                    self.details(bits, codes, block, blank);
                } else {
                    self.finer(bits, codes, block, blank);
                }
            }
        }
    }

    /// The block's level, which is written as the difference to the one before.
    #[inline]
    fn level(&self, bits: &mut Bits<'_>, layer: &mut Layer) -> Option<i32> {
        bits.ready();
        let size = u32::from(self.levels?.symbol(bits) & 15);
        let change = bits.signed(size);
        layer.level = layer.level.wrapping_add(change);
        Some(layer.level)
    }

    fn whole(&self, bits: &mut Bits<'_>, layer: &mut Layer, at: [u32; 2]) {
        let Some(codes) = self.details else { return };
        let Some(level) = self.level(bits, layer) else {
            return;
        };
        if layer.side == Side::One {
            pass_over(bits, codes);
            layer.write_pixel(at, level as i16);
            return;
        }
        let mut block = [0_i16; 64];
        block[0] = level as i16;
        let mut index = 1;
        while index < 64 {
            bits.ready();
            let value = if let Some((length, zeros, value)) = codes.number(bits) {
                bits.skip(length);
                index += zeros;
                value
            } else {
                let symbol = codes.symbol(bits);
                let size = u32::from(symbol & 15);
                if size == 0 {
                    if symbol != 0xF0 {
                        break;
                    }
                    index += 16;
                    continue;
                }
                index += usize::from(symbol >> 4);
                bits.signed(size) as i16
            };
            if let Some(place) = place(&mut block, index) {
                *place = value;
            }
            index += 1;
        }
        if index == 1 {
            layer.write_flat(at, level as i16);
        } else {
            layer.write(at, &block);
        }
    }

    fn details(
        &self,
        bits: &mut Bits<'_>,
        codes: &Huffman,
        block: &mut [i16; 64],
        blank: &mut u32,
    ) {
        if *blank > 0 {
            *blank -= 1;
            return;
        }
        let mut index = self.first;
        while index <= self.last {
            bits.ready();
            let symbol = codes.symbol(bits);
            let (zeros, size) = (u32::from(symbol >> 4), u32::from(symbol & 15));
            if size == 0 {
                if zeros < 15 {
                    *blank = (1 << zeros) - 1 + bits.take(zeros);
                    return;
                }
                index += 16;
                continue;
            }
            index += zeros as usize;
            let value = bits.signed(size);
            if let Some(place) = place(block, index) {
                *place = (value << self.shift) as i16;
            }
            index += 1;
        }
    }

    fn finer(&self, bits: &mut Bits<'_>, codes: &Huffman, block: &mut [i16; 64], blank: &mut u32) {
        let step = 1_i16 << self.shift;
        let refine = |bits: &mut Bits<'_>, value: &mut i16| {
            if bits.bit() && *value & step == 0 {
                *value = value.wrapping_add(if *value > 0 { step } else { -step });
            }
        };
        let mut index = self.first;
        if *blank == 0 {
            while index <= self.last {
                bits.ready();
                let symbol = codes.symbol(bits);
                let (mut zeros, size) = (u32::from(symbol >> 4), symbol & 15);
                let mut new = 0;
                if size > 0 {
                    new = if bits.bit() { step } else { -step };
                } else if zeros < 15 {
                    *blank = (1 << zeros) + bits.take(zeros);
                    break;
                }
                // Over so many zeros; what is not zero on the way gets its next bit.
                while index <= self.last {
                    let Some(value) = place(block, index) else {
                        return;
                    };
                    index += 1;
                    if *value != 0 {
                        refine(bits, value);
                    } else if zeros == 0 {
                        *value = new;
                        break;
                    } else {
                        zeros -= 1;
                    }
                }
            }
        }
        if *blank > 0 {
            *blank -= 1;
            for index in index..=self.last {
                if let Some(value) = place(block, index).filter(|value| **value != 0) {
                    refine(bits, value);
                }
            }
        }
    }
}

/// Where the frequency that the file lists at `index` belongs.
#[inline]
fn place(block: &mut [i16; 64], index: usize) -> Option<&mut i16> {
    block.get_mut(usize::from(*ZIGZAG.get(index)?))
}

/// Reads over a block's details, for a picture so small that only levels show.
fn pass_over(bits: &mut Bits<'_>, codes: &Huffman) {
    let mut index = 1;
    while index < 64 {
        bits.ready();
        if let Some(run) = codes.run(bits, 64 - index) {
            bits.skip(run.bits());
            if run.ends() {
                return;
            }
            index += run.places();
            continue;
        }
        let symbol = codes.symbol(bits);
        let size = u32::from(symbol & 15);
        if size == 0 && symbol != 0xF0 {
            return;
        }
        bits.skip(size);
        index += usize::from(symbol >> 4) + 1;
    }
}
