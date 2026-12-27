//! QR codes for short texts such as an address: bytes, versions 1 to 10, with error correction
//! M, or L when the text is too long for M. That takes up to 271 bytes.

/// The version up to which codes are made. An address needs 4; the largest has 57 modules a
/// side, which a phone still reads off a screen.
const LARGEST: usize = 10;

/// How much of a code may be unreadable: about 7 % or 15 %.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    L,
    M,
}

/// What one version holds at one level: the bytes of error correction of each block, and the
/// blocks.
type Blocks = (usize, usize);

const L: [Blocks; LARGEST] = [
    (7, 1),
    (10, 1),
    (15, 1),
    (20, 1),
    (26, 1),
    (18, 2),
    (20, 2),
    (24, 2),
    (30, 2),
    (18, 4),
];
const M: [Blocks; LARGEST] = [
    (10, 1),
    (16, 1),
    (26, 1),
    (18, 2),
    (24, 2),
    (16, 4),
    (18, 4),
    (22, 4),
    (22, 5),
    (26, 5),
];

/// The size of a code and how its bytes are split up.
#[derive(Clone, Copy, Debug)]
struct Layout {
    version: usize,
    level: Level,
    correction: usize,
    blocks: usize,
    /// All bytes, of the text and of its error correction.
    bytes: usize,
}

impl Layout {
    /// The smallest that takes `length` bytes of text.
    fn for_text(length: usize) -> Option<Self> {
        let of = |level: Level, table: [Blocks; LARGEST]| {
            table
                .into_iter()
                .zip(1..)
                .map(move |((correction, blocks), version)| Self {
                    bytes: modules_for_data(version) / 8,
                    version,
                    level,
                    correction,
                    blocks,
                })
        };
        let mut layouts = of(Level::M, M).chain(of(Level::L, L));
        layouts.find(|layout| 4 + layout.count_bits() + length * 8 <= layout.data() * 8)
    }

    /// The bits that say how long the text is.
    fn count_bits(self) -> usize {
        if self.version <= 9 { 8 } else { 16 }
    }

    /// The bytes left for data.
    fn data(self) -> usize {
        self.bytes - self.correction * self.blocks
    }

    fn side(self) -> usize {
        self.version * 4 + 17
    }
}

/// The modules that carry data, for a version from 1 to 10.
fn modules_for_data(version: usize) -> usize {
    let all = (16 * version + 128) * version + 64;
    match version {
        1 => all,
        2..=6 => all - 25,
        // More alignment patterns, and the version itself twice.
        _ => all - 140 - 36,
    }
}

/// A finished code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    side: usize,
    dark: Vec<bool>,
}

impl Code {
    /// The code for `text`, or `None` when it is too long for one.
    pub fn new(text: &[u8]) -> Option<Self> {
        let layout = Layout::for_text(text.len())?;
        let mut grid = Grid::new(layout.side());
        grid.draw_patterns(layout.version);
        grid.place(&spread(&data(text, layout), layout));
        // The mask that leaves the fewest things a camera takes for something else.
        let masked = (0..8).map(|mask| {
            let mut grid = grid.clone();
            grid.mask(mask);
            grid.draw_format(layout.level, mask);
            (grid.penalty(), grid)
        });
        let (_, best) = masked.min_by_key(|(penalty, _)| *penalty)?;
        Some(Self {
            side: best.side,
            dark: best.dark,
        })
    }

    /// The modules along one side, without the four light ones a camera wants all around it.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Whether the module is dark.
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.side && self.dark.get(y * self.side + x) == Some(&true)
    }
}

/// The text as the bytes of a code: what it is, how long it is, itself, and filling.
fn data(text: &[u8], layout: Layout) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::with_capacity(layout.data() * 8);
    let mut put = |value: usize, count: usize| {
        bits.extend((0..count).rev().map(|at| value >> at & 1 == 1));
    };
    // Four bits say that these are bytes.
    put(0b0100, 4);
    put(text.len(), layout.count_bits());
    for &byte in text {
        put(byte.into(), 8);
    }
    let end = (layout.data() * 8 - bits.len()).min(4);
    bits.extend(std::iter::repeat_n(false, end));
    let byte = |bits: &[bool]| {
        let bits = (0..8).map(|at| u8::from(bits.get(at) == Some(&true)));
        bits.fold(0, |byte, bit| byte << 1 | bit)
    };
    let mut bytes: Vec<u8> = bits.chunks(8).map(byte).collect();
    let filling = [0xEC, 0x11].into_iter().cycle();
    bytes.extend(filling.take(layout.data() - bytes.len()));
    bytes
}

/// Splits the bytes in blocks, adds the error correction of each, and takes from all blocks in
/// turn: a scratch then costs each of them a little.
fn spread(data: &[u8], layout: Layout) -> Vec<u8> {
    let divisor = divisor(layout.correction);
    let short = layout.data() / layout.blocks;
    let long = layout.data() % layout.blocks;
    // The last blocks are one byte longer when it does not come out even.
    let mut rest = data;
    let mut blocks: Vec<&[u8]> = Vec::new();
    for at in 0..layout.blocks {
        let length = short + usize::from(at >= layout.blocks - long);
        let (block, after) = rest.split_at_checked(length).unwrap_or((rest, &[]));
        blocks.push(block);
        rest = after;
    }
    let corrections: Vec<Vec<u8>> = blocks
        .iter()
        .map(|block| remainder(block, &divisor))
        .collect();
    let mut out = Vec::with_capacity(layout.bytes);
    for at in 0..=short {
        out.extend(blocks.iter().filter_map(|block| block.get(at)));
    }
    for at in 0..layout.correction {
        out.extend(corrections.iter().filter_map(|block| block.get(at)));
    }
    out
}

/// The product of two numbers of the field with 256 elements that the codes reckon in.
fn times(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0, |product: u8, bit| {
        let doubled = product << 1 ^ if product & 0x80 == 0 { 0 } else { 0x1D };
        doubled ^ if b >> bit & 1 == 1 { a } else { 0 }
    })
}

/// The polynomial that `degree` bytes of error correction are the remainder of, without its
/// first coefficient, which is 1.
fn divisor(degree: usize) -> Vec<u8> {
    let mut out = vec![0; degree];
    if let Some(last) = out.last_mut() {
        *last = 1;
    }
    let mut root = 1;
    for _ in 0..degree {
        let next: Vec<u8> = out.iter().skip(1).copied().chain([0]).collect();
        for (value, next) in out.iter_mut().zip(next) {
            *value = times(*value, root) ^ next;
        }
        root = times(root, 2);
    }
    out
}

fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut out = vec![0; divisor.len()];
    for &byte in data {
        let factor = byte ^ out.first().copied().unwrap_or(0);
        let shifted: Vec<u8> = out.iter().skip(1).copied().chain([0]).collect();
        for ((value, shifted), &by) in out.iter_mut().zip(shifted).zip(divisor) {
            *value = shifted ^ times(by, factor);
        }
    }
    out
}

/// A code while it is drawn.
#[derive(Clone, Debug)]
struct Grid {
    side: usize,
    dark: Vec<bool>,
    /// The modules that belong to the patterns: they hold no data and no mask changes them.
    fixed: Vec<bool>,
}

impl Grid {
    fn new(side: usize) -> Self {
        Self {
            side,
            dark: vec![false; side * side],
            fixed: vec![false; side * side],
        }
    }

    fn fix(&mut self, x: usize, y: usize, dark: bool) {
        let at = y * self.side + x;
        if x < self.side
            && let (Some(module), Some(fixed)) = (self.dark.get_mut(at), self.fixed.get_mut(at))
        {
            (*module, *fixed) = (dark, true);
        }
    }

    /// Rings around a middle, `reach` modules to each side; `light` are the rings left out.
    fn draw_rings(&mut self, middle: (usize, usize), reach: usize, light: &[usize]) {
        let (x, y) = middle;
        for down in 0..=2 * reach {
            for right in 0..=2 * reach {
                let ring = right.abs_diff(reach).max(down.abs_diff(reach));
                // A ring may be partly outside.
                if let (Some(x), Some(y)) = (
                    (x + right).checked_sub(reach),
                    (y + down).checked_sub(reach),
                ) {
                    self.fix(x, y, !light.contains(&ring));
                }
            }
        }
    }

    fn draw_patterns(&mut self, version: usize) {
        let side = self.side;
        for at in 0..side {
            self.fix(6, at, at % 2 == 0);
            self.fix(at, 6, at % 2 == 0);
        }
        // The three large ones in the corners, each with a light border.
        for middle in [(3, 3), (side - 4, 3), (3, side - 4)] {
            self.draw_rings(middle, 4, &[2, 4]);
        }
        let places: &[usize] = match version {
            1 => &[],
            2..=6 => &[6, side - 7],
            _ => &[6, version * 2 + 8, side - 7],
        };
        for &x in places {
            for &y in places {
                let corner = |at| at == 6 || at == side - 7;
                if !(corner(x) && corner(y)) || (x != 6 && y != 6) {
                    self.draw_rings((x, y), 2, &[1]);
                }
            }
        }
        // The place of the format; what it says depends on the mask.
        self.draw_format(Level::M, 0);
        if version >= 7 {
            let bits = version << 12 | check_bits(version, 12, 0x1F25);
            for at in 0..18 {
                let dark = bits >> at & 1 == 1;
                self.fix(side - 11 + at % 3, at / 3, dark);
                self.fix(at / 3, side - 11 + at % 3, dark);
            }
        }
    }

    /// Writes twice which level and which mask this is.
    fn draw_format(&mut self, level: Level, mask: usize) {
        let side = self.side;
        let data = mask | if level == Level::L { 0b01000 } else { 0 };
        let bits = (data << 10 | check_bits(data, 10, 0x537)) ^ 0x5412;
        for at in 0..15 {
            let dark = bits >> at & 1 == 1;
            // Around the pattern at the top left, past the dotted lines.
            match at {
                0..=5 => self.fix(8, at, dark),
                6 | 7 => self.fix(8, at + 1, dark),
                8 => self.fix(7, 8, dark),
                _ => self.fix(14 - at, 8, dark),
            }
            // Half beside each of the other two.
            if at < 8 {
                self.fix(side - 1 - at, 8, dark);
            } else {
                self.fix(8, side - 15 + at, dark);
            }
        }
        self.fix(8, side - 8, true);
    }

    /// Fills the bytes in: up and down in pairs of columns from the right, around the patterns.
    fn place(&mut self, bytes: &[u8]) {
        let mut bits = bytes
            .iter()
            .flat_map(|byte| (0..8).rev().map(move |at| byte >> at & 1 == 1));
        let pairs = (self.side - 1) / 2;
        for pair in 0..pairs {
            let right = self.side - 1 - 2 * pair;
            // The upright dotted line has a column to itself.
            let right = if right <= 6 { right - 1 } else { right };
            for step in 0..self.side {
                let y = if pair % 2 == 0 {
                    self.side - 1 - step
                } else {
                    step
                };
                for x in [right, right - 1] {
                    let at = y * self.side + x;
                    if self.fixed.get(at) == Some(&false)
                        && let (Some(module), Some(bit)) = (self.dark.get_mut(at), bits.next())
                    {
                        *module = bit;
                    }
                }
            }
        }
    }

    fn mask(&mut self, mask: usize) {
        let modules = self.dark.iter_mut().zip(&self.fixed).enumerate();
        for (at, (dark, _)) in modules.filter(|(_, (_, fixed))| !**fixed) {
            let (x, y) = (at % self.side, at / self.side);
            *dark ^= match mask {
                0 => (x + y) % 2 == 0,
                1 => y % 2 == 0,
                2 => x % 3 == 0,
                3 => (x + y) % 3 == 0,
                4 => (x / 3 + y / 2) % 2 == 0,
                5 => x * y % 2 + x * y % 3 == 0,
                6 => (x * y % 2 + x * y % 3) % 2 == 0,
                _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
            };
        }
    }

    /// How much there is of what confuses a camera: runs of one colour, blocks of it, things
    /// that look like the patterns in the corners, and more of one colour than of the other.
    fn penalty(&self) -> usize {
        let side = self.side;
        let dark = |x: usize, y: usize| self.dark.get(y * side + x) == Some(&true);
        let lines = (0..side).flat_map(|a| {
            let row: Vec<bool> = (0..side).map(|b| dark(b, a)).collect();
            [row, (0..side).map(|b| dark(a, b)).collect()]
        });
        let of_lines: usize = lines.map(|line| line_penalty(&line)).sum();
        let is_block = |x, y| {
            let colour = dark(x, y);
            let others = [dark(x + 1, y), dark(x, y + 1), dark(x + 1, y + 1)];
            others.iter().all(|&other| other == colour)
        };
        let blocks = (0..side - 1).flat_map(|y| (0..side - 1).map(move |x| (x, y)));
        let blocks = blocks.filter(|&(x, y)| is_block(x, y)).count();
        let all = side * side;
        let darks = self.dark.iter().filter(|&&dark| dark).count();
        let uneven = (darks * 20)
            .abs_diff(all * 10)
            .div_ceil(all)
            .saturating_sub(1);
        of_lines + blocks * 3 + uneven * 10
    }
}

fn line_penalty(line: &[bool]) -> usize {
    /// Like the middle of a pattern in the corners, with light beside it.
    const LOOKS_LIKE_CORNER: [bool; 11] = [
        true, false, true, true, true, false, true, false, false, false, false,
    ];
    let runs = line.chunk_by(|a, b| a == b).map(<[bool]>::len);
    let runs: usize = runs
        .filter(|&length| length >= 5)
        .map(|length| length - 2)
        .sum();
    let corner = |part: &&[bool]| {
        **part == LOOKS_LIKE_CORNER || part.iter().rev().eq(LOOKS_LIKE_CORNER.iter())
    };
    runs + line.windows(11).filter(corner).count() * 40
}

/// `count` bits with which a reader puts wrong bits of `value` right.
fn check_bits(value: usize, count: usize, polynomial: usize) -> usize {
    (0..count).fold(value, |rest, _| {
        (rest << 1) ^ ((rest >> (count - 1)) * polynomial)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a code the way a camera's program does, from the standard: the format, the mask,
    /// the bytes in their order, and the error correction, which has to come out as nothing.
    fn read(code: &Code) -> Vec<u8> {
        let side = code.side();
        let version = (side - 17) / 4;
        let bit = |x, y| usize::from(code.is_dark(x, y));
        let column = (0..6)
            .map(|y| bit(8, y))
            .chain([bit(8, 7), bit(8, 8), bit(7, 8)]);
        let format = column.chain((0..6).rev().map(|x| bit(x, 8)));
        let format = format.enumerate().fold(0, |all, (at, bit)| all | bit << at) ^ 0x5412;
        let (level, mask) = (format >> 13, format >> 10 & 7);
        assert_eq!(check_bits(format >> 10, 10, 0x537), format & 0x3ff);
        let (correction, blocks) = if level == 1 {
            L[version - 1]
        } else {
            M[version - 1]
        };
        let mut grid = Grid::new(side);
        grid.draw_patterns(version);
        let fixed = grid.fixed.clone();
        grid.dark.clone_from(&code.dark);
        grid.mask(mask);
        let mut bits = Vec::new();
        let mut right = side - 1;
        let mut up = true;
        while right > 0 {
            if right == 6 {
                right -= 1;
            }
            for step in 0..side {
                let y = if up { side - 1 - step } else { step };
                for x in [right, right - 1] {
                    if !fixed[y * side + x] {
                        bits.push(grid.dark[y * side + x]);
                    }
                }
            }
            up = !up;
            right = right.saturating_sub(2);
        }
        let byte = |bits: &[bool; 8]| bits.iter().fold(0, |byte, &bit| byte << 1 | u8::from(bit));
        let bytes: Vec<u8> = bits.as_chunks().0.iter().map(byte).collect();
        let data = bytes.len() - correction * blocks;
        let (short, long) = (data / blocks, data % blocks);
        let mut each = vec![Vec::new(); blocks];
        let mut bytes = bytes.into_iter();
        for at in 0..=short {
            for (n, block) in each.iter_mut().enumerate() {
                if at < short || n >= blocks - long {
                    block.push(bytes.next().unwrap());
                }
            }
        }
        let data: Vec<u8> = each.concat();
        for _ in 0..correction {
            for block in &mut each {
                block.push(bytes.next().unwrap());
            }
        }
        for block in &each {
            for power in 0..correction {
                let root = (0..power).fold(1, |root, _| times(root, 2));
                let sum = block.iter().fold(0, |sum, &byte| times(sum, root) ^ byte);
                assert_eq!(sum, 0, "a byte is wrong");
            }
        }
        let nibble = |at: usize| usize::from(data[at / 2] >> (4 * (1 - at % 2)) & 15);
        let number =
            |at: usize, count: usize| (at..at + count).fold(0, |n, at| n << 4 | nibble(at));
        assert_eq!(nibble(0), 4, "bytes");
        let count = if version <= 9 { 2 } else { 4 };
        let length = number(1, count);
        (0..length)
            .map(|at| number(1 + count + 2 * at, 2) as u8)
            .collect()
    }

    #[test]
    fn every_length_reads_back() {
        let text = |length| {
            let text = format!("http://192.168.1.23:47250/{}", "aZ09-_".repeat(60));
            text.into_bytes()[..length].to_vec()
        };
        let mut sides: Vec<usize> = Vec::new();
        for length in 1..=271 {
            let code = Code::new(&text(length)).unwrap();
            assert_eq!(read(&code), text(length));
            sides.push(code.side());
        }
        sides.dedup();
        assert_eq!(sides.first(), Some(&21));
        assert_eq!(sides.iter().max(), Some(&57));
        assert_eq!(Code::new(&text(272)), None);
    }

    /// So that a mistake made both in drawing and in reading above is noticed.
    #[test]
    fn a_known_code_comes_out_the_same() {
        let code = Code::new(b"http://10.0.0.5/").unwrap();
        let rows = (0..code.side()).map(|y| {
            let row = (0..code.side()).map(|x| if code.is_dark(x, y) { '#' } else { '.' });
            row.collect::<String>()
        });
        let rows: Vec<String> = rows.collect();
        assert_eq!(rows.join("\n"), KNOWN);
    }

    const KNOWN: &str = "\
#######.########..#######
#.....#.###..###..#.....#
#.###.#.#.#..##...#.###.#
#.###.#...###.###.#.###.#
#.###.#.##.#.#.#..#.###.#
#.....#..######...#.....#
#######.#.#.#.#.#.#######
..........##..###........
#..######.#..##.##..#.###
.##.#..#.###..###...####.
#..##.#..##...###...##..#
.##..#...####.#..#...####
.##...##.##..###.##.....#
###....#..#.#..#.#.##..#.
##..####..#...###.#..####
#.##.#.#.#..####..#.#.#.#
#.###.#.#..##...#####.##.
........####....#...#..#.
#######.#...###.#.#.##..#
#.....#.####.#..#...#...#
#.###.#.##.#.#.#######..#
#.###.#.#.#.##..#.##.#.##
#.###.#..#.#.#.#.#..#.###
#.....#....###.#...##.###
#######.#.####.###...#..#";
}
