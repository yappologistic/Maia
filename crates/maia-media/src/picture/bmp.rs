//! BMP, plain or with colour masks, and the pictures of the same kind inside an icon file.

use super::Raw;
use super::header::At;
use super::scale::Rows;
use crate::pixels::PIXEL;

/// Where the pixels start in a file, behind its own short header.
const FILE_HEADER: usize = 14;

/// How the picture is stored.
struct Layout {
    size: [u32; 2],
    from_top: bool,
    depth: u32,
    /// Which bits are red, green, blue and alpha, for the depths that have no palette.
    masks: [u32; 4],
    palette: Vec<[u8; 4]>,
    /// Where the pixels start, and the bytes of a row.
    pixels: usize,
    row: usize,
}

/// A BMP file, made to fit a square of `most`.
pub(super) fn decode(bytes: &[u8], most: u32) -> Option<Raw> {
    let start = bytes.le32(10)? as usize;
    let layout = Layout::read(bytes, FILE_HEADER, Some(start))?;
    let (rgba, size) = layout.rows(bytes, most, None)?;
    Some(Raw::plain(rgba, size))
}

/// A picture inside an icon file: no header of its own, half as high as it says, and with a
/// mask of what is clear behind it.
pub(super) fn decode_icon(bytes: &[u8], most: u32) -> Option<Raw> {
    let mut layout = Layout::read(bytes, 0, None)?;
    layout.size[1] /= 2;
    if layout.size[1] == 0 {
        return None;
    }
    let mask = layout.pixels + layout.row * layout.size[1] as usize;
    let mask = (layout.depth < 32).then_some(mask);
    let (rgba, size) = layout.rows(bytes, most, mask)?;
    Some(Raw::plain(rgba, size))
}

/// As many colours as `count`, each in as many bytes as `entry`.
fn palette(bytes: Option<&[u8]>, entry: usize, count: usize) -> Vec<[u8; 4]> {
    let colour = |entry: &[u8]| match *entry {
        [blue, green, red, ..] => [red, green, blue, 255],
        _ => [0, 0, 0, 255],
    };
    let entries = bytes.unwrap_or_default().chunks_exact(entry);
    entries.take(count).map(colour).collect()
}

/// The masks that are written at `at`.
fn masks(bytes: &[u8], at: usize, has_alpha: bool) -> Option<[u32; 4]> {
    let alpha = if has_alpha { bytes.le32(at + 12)? } else { 0 };
    let [red, green, blue] = [bytes.le32(at)?, bytes.le32(at + 4)?, bytes.le32(at + 8)?];
    Some([red, green, blue, alpha])
}

impl Layout {
    fn read(bytes: &[u8], header: usize, pixels: Option<usize>) -> Option<Self> {
        let header_size = bytes.le32(header)? as usize;
        let old = header_size == 12;
        let (width, height, depth, packing) = if old {
            let (width, height) = (bytes.le16(header + 4)?, bytes.le16(header + 6)?);
            (width, height.cast_signed(), bytes.le16(header + 10)?, 0)
        } else {
            (
                bytes.le32(header + 4)?,
                bytes.le32(header + 8)?.cast_signed(),
                bytes.le16(header + 14)?,
                bytes.le32(header + 16)?,
            )
        };
        // Below zero counts for nothing across.
        let width = u32::try_from(width.cast_signed()).ok()?;
        let size = [width, height.unsigned_abs()];
        let known = matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) && matches!(packing, 0 | 3 | 6);
        if !known || !super::allowed(size) {
            return None;
        }
        let entry = if old { 3 } else { 4 };
        let palette = if depth <= 8 {
            let listed = if old { 0 } else { bytes.le32(header + 32)? };
            // Never more than there are values for.
            let count = match listed {
                0 => 1 << depth,
                count => count.min(1 << depth),
            };
            palette(bytes.get(header + header_size..), entry, count as usize)
        } else {
            vec![]
        };
        let masks = match (packing, depth) {
            (0, 16) => [0x7C00, 0x03E0, 0x001F, 0],
            (0, 32) => [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000],
            (0, _) => [0; 4],
            _ => {
                // In the header when it is long enough for them, else right behind it.
                let at = header + if header_size >= 52 { 40 } else { header_size };
                masks(bytes, at, header_size >= 56 || packing == 6)?
            }
        };
        let behind = header + header_size + palette.len() * entry;
        Some(Self {
            size,
            from_top: height < 0,
            depth,
            masks,
            palette,
            pixels: pixels.unwrap_or(behind),
            row: (width as usize * depth as usize).div_ceil(32) * 4,
        })
    }

    /// The picture, the row at the top first. `mask` is where bits say what is clear.
    fn rows(&self, bytes: &[u8], most: u32, mask: Option<usize>) -> Option<(Vec<u8>, [u32; 2])> {
        let [width, height] = self.size.map(|side| side as usize);
        let mut rows = Rows::new(self.size, most);
        let mut row = vec![0; width * PIXEL];
        // Many programs leave the alpha at zero and mean a picture without any.
        let opaque = self.masks[3] == 0 || (self.depth == 32 && self.is_all_clear(bytes));
        for line in 0..height {
            let stored = if self.from_top {
                line
            } else {
                height - 1 - line
            };
            let at = self.pixels.checked_add(stored * self.row)?;
            // The last row may lack the bytes that only fill it up.
            let packed = (width * self.depth as usize).div_ceil(8);
            self.unpack(bytes.get(at..at.checked_add(packed)?)?, &mut row);
            let (pixels, _) = row.as_chunks_mut::<PIXEL>();
            if opaque {
                for pixel in pixels.iter_mut() {
                    pixel[3] = 255;
                }
            }
            if let Some(mask) = mask {
                let at = mask + stored * width.div_ceil(32) * 4;
                let bits = bytes.get(at..).unwrap_or_default();
                for (index, pixel) in pixels.iter_mut().enumerate() {
                    let clear = bits
                        .get(index / 8)
                        .is_some_and(|byte| byte >> (7 - index % 8) & 1 == 1);
                    if clear {
                        *pixel = [0; PIXEL];
                    }
                }
            }
            rows.push(&row);
        }
        Some(rows.finish())
    }

    fn unpack(&self, packed: &[u8], row: &mut [u8]) {
        let pixels = row.as_chunks_mut::<PIXEL>().0.iter_mut();
        match self.depth {
            16 => {
                for (pixel, two) in pixels.zip(packed.as_chunks::<2>().0) {
                    *pixel = self.masked(u32::from(u16::from_le_bytes(*two)));
                }
            }
            24 => {
                for (pixel, &[blue, green, red]) in pixels.zip(packed.as_chunks::<3>().0) {
                    *pixel = [red, green, blue, 255];
                }
            }
            32 => {
                for (pixel, four) in pixels.zip(packed.as_chunks::<4>().0) {
                    *pixel = self.masked(u32::from_le_bytes(*four));
                }
            }
            depth => {
                let depth = depth as usize;
                let low = (1_u16 << depth) - 1;
                for (index, pixel) in pixels.enumerate() {
                    let bit = index * depth;
                    let byte = packed.get(bit / 8).copied().unwrap_or(0);
                    let value = u16::from(byte) >> (8 - depth - bit % 8) & low;
                    let colour = self.palette.get(usize::from(value));
                    *pixel = colour.copied().unwrap_or([0, 0, 0, 255]);
                }
            }
        }
    }

    fn masked(&self, value: u32) -> [u8; 4] {
        self.masks.map(|mask| {
            if mask == 0 {
                return 0;
            }
            let shift = mask.trailing_zeros();
            let most = u64::from(mask >> shift);
            (u64::from((value & mask) >> shift) * 255 / most) as u8
        })
    }

    fn is_all_clear(&self, bytes: &[u8]) -> bool {
        let length = self.row * self.size[1] as usize;
        let stored = bytes.get(self.pixels..).unwrap_or_default();
        let stored = stored.get(..length).unwrap_or(stored);
        let (pixels, _) = stored.as_chunks::<4>();
        pixels
            .iter()
            .all(|&four| u32::from_le_bytes(four) & self.masks[3] == 0)
    }
}
