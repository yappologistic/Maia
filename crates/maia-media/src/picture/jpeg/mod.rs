//! JPEG, read straight at a half, a quarter or an eighth of its size when that is enough.
//!
//! A photo of a camera is a hundred times larger than its thumbnail. Making it at full size
//! first costs most of the time and all of the memory; reading only the lower frequencies of
//! each block gives the smaller picture at once, and the colours are scaled one by one before
//! they are put together. A file that breaks off is shown as far as it goes.

mod bits;
mod head;
mod huffman;
mod layer;
mod scan;
mod transform;

use crate::picture::scale::{self, Plane, fit, to_byte};
use bits::Bits;
use head::{Component, Scan, Tables};
use layer::Layer;
use transform::Side;

pub(crate) use head::{Frame, read};

/// Passes over one picture. A dozen is usual; a file with thousands is there to keep us busy.
const MOST_SCANS: usize = 100;

/// A picture's pixels and what it says about them.
pub(crate) struct Decoded {
    /// At most as large as was asked for, not yet turned.
    pub(crate) size: [u32; 2],
    pub(crate) rgba: Vec<u8>,
    pub(crate) profile: Vec<u8>,
}

/// How the colours are written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Colours {
    Grey,
    Rgb,
    /// Brightness and two differences.
    Ycc,
    /// Inks, or what they leave.
    Inks {
        ycc: bool,
        inverted: bool,
    },
}

/// Reads a JPEG so that it fits a square of `most`.
pub(crate) fn decode(bytes: &[u8], most: u32) -> Option<Decoded> {
    let (mut frame, mut notes) = read(bytes)?;
    if let [only] = frame.components.as_mut_slice() {
        // A picture of one colour is always read block by block.
        (only.across, only.down) = (1, 1);
    }
    let target = fit([frame.width, frame.height], most);
    let mut layers = layers(&frame, target);
    let units = units(&frame);
    let mut tables = Tables::default();
    let mut at = 2;
    let mut scans = 0;
    while let Some(segment) = head::segment(bytes, at) {
        at = segment.end;
        if segment.marker != 0xDA {
            notes.read(&segment);
            if tables.read(&segment).is_none() {
                break;
            }
            continue;
        }
        let Some(scan) = Scan::read(segment.body, &frame) else {
            break;
        };
        scans += 1;
        if scans > MOST_SCANS {
            break;
        }
        begin(&mut layers, &scan, &tables);
        // Where only levels are shown, the scans with everything else are passed over.
        if frame.progressive && scan.first > 0 && layers.iter().all(|l| l.side == Side::One) {
            continue;
        }
        let mut bits = Bits::new(bytes, at);
        scan::read(
            &mut bits,
            &scan,
            frame.progressive,
            &tables,
            &mut layers,
            units,
        );
        at = bits.position();
    }
    // Without a single block there is nothing to show.
    if scans == 0 || layers.iter().any(|layer| layer.factors.is_none()) {
        return None;
    }
    let plane = |mut layer: Layer| {
        layer.finish();
        let plane = Plane {
            bytes: &layer.pixels,
            stride: layer.stride,
            extent: layer.extent,
        };
        scale::plane(&plane, target[0] as usize, target[1] as usize)
    };
    let planes: Vec<Vec<u8>> = layers.into_iter().map(plane).collect();
    let rgba = join(&planes, colours(&frame, notes.adobe))?;
    Some(Decoded {
        size: target,
        rgba,
        profile: notes.profile(),
    })
}

/// Readies those of `layers` that `scan` is about: the first says by which table each was made.
fn begin(layers: &mut [Layer], scan: &Scan, tables: &Tables) {
    for &(index, ..) in &scan.parts {
        if let Some(layer) = layers.get_mut(index) {
            layer.level = 0;
            let steps = tables.steps.get(usize::from(layer.part.table));
            if let (None, Some(Some(steps))) = (&layer.factors, steps) {
                layer.factors = Some(Box::new(transform::factors(steps, layer.side)));
            }
        }
    }
}

/// How many blocks wide and high the pieces are in which all colours come together.
fn units(frame: &Frame) -> [u32; 2] {
    let most = |of: fn(&Component) -> u32| frame.components.iter().map(of).max().unwrap_or(1);
    [
        frame.width.div_ceil(8 * most(|part| part.across)),
        frame.height.div_ceil(8 * most(|part| part.down)),
    ]
}

/// How far below what is wanted a scale may stay, in 32nds: a photo of 4032 pixels read at a
/// quarter has 1008, and nobody sees that they were stretched to 1024.
const STRETCH: u32 = 1;

/// The smallest scale at which `size` pixels are enough for `target`.
fn side(size: [f64; 2], target: [u32; 2]) -> Side {
    let enough = |side: &Side| {
        let got = |size: f64| size * side.pixels() as f64 / 8.0;
        let wanted = |target: u32| f64::from(target) * f64::from(32 - STRETCH) / 32.0;
        size.into_iter()
            .zip(target)
            .all(|(size, target)| got(size) >= wanted(target))
    };
    Side::ALL.into_iter().find(enough).unwrap_or(Side::Eight)
}

/// The colours to read, each at the smallest scale that is enough.
fn layers(frame: &Frame, target: [u32; 2]) -> Vec<Layer> {
    let units = units(frame);
    frame
        .components
        .iter()
        .map(|&part| Layer::new(frame, part, units, target))
        .collect()
}

/// What reading the picture at `most` takes in memory while it is at work.
pub(crate) fn cost(frame: &Frame, most: u32) -> u64 {
    let target = fit([frame.width, frame.height], most);
    let units = units(frame);
    let layers = frame.components.iter().map(|part| {
        let (_, side) = layer::extent(frame, part, target);
        let blocks = u64::from(units[0] * part.across) * u64::from(units[1] * part.down);
        let pixels = side.pixels() as u64;
        let stored = match (frame.progressive, side) {
            (false, _) => 0,
            (true, Side::One) => 2,
            (true, _) => 128,
        };
        blocks * (pixels * pixels + stored)
    });
    layers.sum::<u64>() + u64::from(target[0]) * u64::from(target[1]) * 8
}

fn colours(frame: &Frame, adobe: Option<u8>) -> Colours {
    let ids: Vec<u8> = frame.components.iter().map(|part| part.id).collect();
    match (ids.as_slice(), adobe) {
        ([_], _) => Colours::Grey,
        ([_, _, _], Some(0)) | (b"RGB", None) => Colours::Rgb,
        ([_, _, _, _], adobe) => Colours::Inks {
            ycc: adobe == Some(2),
            inverted: adobe.is_some(),
        },
        _ => Colours::Ycc,
    }
}

/// Puts the colours together as red, green, blue and alpha.
fn join(planes: &[Vec<u8>], colours: Colours) -> Option<Vec<u8>> {
    let mut out = vec![255; planes.first()?.len() * 4];
    let (pixels, _) = out.as_chunks_mut::<4>();
    match (planes, colours) {
        ([grey], _) => {
            for (out, &grey) in pixels.iter_mut().zip(grey) {
                *out = [grey, grey, grey, 255];
            }
        }
        ([red, green, blue], _) => {
            let parts = red.iter().zip(green).zip(blue);
            if colours == Colours::Ycc {
                for (out, ((&a, &b), &c)) in pixels.iter_mut().zip(parts) {
                    *out = ycc(a, b, c);
                }
            } else {
                for (out, ((&red, &green), &blue)) in pixels.iter_mut().zip(parts) {
                    *out = [red, green, blue, 255];
                }
            }
        }
        ([first, second, third, black], Colours::Inks { ycc, inverted }) => {
            let parts = first.iter().zip(second).zip(third).zip(black);
            for (out, (((&a, &b), &c), &black)) in pixels.iter_mut().zip(parts) {
                let inks = if ycc { rgb(a, b, c) } else { [a, b, c] };
                // Adobe writes how much paper is left, others how much ink there is.
                let left = |ink: u8| u32::from(if inverted { ink } else { 255 - ink });
                let [red, green, blue] =
                    inks.map(|ink| ((left(ink) * left(black) + 127) / 255) as u8);
                *out = [red, green, blue, 255];
            }
        }
        _ => return None,
    }
    Some(out)
}

/// Brightness and two differences as red, green and blue.
#[inline]
fn rgb(level: u8, blue: u8, red: u8) -> [u8; 3] {
    let [red, green, blue, _] = ycc(level, blue, red);
    [red, green, blue]
}

/// The same as a whole pixel, in steps that the compiler can do for several pixels at once.
#[inline]
fn ycc(level: u8, blue: u8, red: u8) -> [u8; 4] {
    let level = f32::from(level);
    let (blue, red) = (f32::from(blue) - 128.0, f32::from(red) - 128.0);
    let green = level - 0.344_136_3 * blue - 0.714_136_3 * red;
    let (red, blue) = (level + 1.402 * red, level + 1.772 * blue);
    let pixel = to_byte(red) | to_byte(green) << 8 | to_byte(blue) << 16 | 255 << 24;
    pixel.to_le_bytes()
}
