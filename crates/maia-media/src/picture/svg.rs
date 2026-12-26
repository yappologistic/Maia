//! Drawings.

use std::path::Path;
use std::sync::Arc;

use maia_base::files;
use rune_svg::{DecodedRaster, MAX_SVG_SIDE, SvgOptions, compile_svg, render_compiled_svg_pixmap};

use super::Picture;
use crate::pixels::Pixels;

/// The largest drawing that is read. Maps of whole countries stay below it.
const LARGEST: u64 = 16 << 20;
/// How large a picture inside a drawing is kept.
const INSIDE: u32 = 2048;

/// Whether the extension is a drawing's.
pub fn is_drawing(extension: &str) -> bool {
    ["svg", "svgz"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// The drawing at `path`, its longer side drawn `side` pixels long. The size it gives is the
/// one the document says.
pub fn load(path: &Path, side: u32) -> Option<Picture> {
    let bytes = files::read_start(path, LARGEST + 1)?;
    draw(&bytes, side, [0, 0, 0])
}

/// Draws an SVG with its longer side `side` pixels long. `colour` is what `currentColor` means.
pub fn draw(bytes: &[u8], side: u32, colour: [u8; 3]) -> Option<Picture> {
    if bytes.len() as u64 > LARGEST {
        return None;
    }
    let [red, green, blue] = colour;
    let options = SvgOptions {
        current_color: [red, green, blue, 255],
        raster_decode: Some(Arc::new(|_, bytes| Ok(inside(bytes)))),
        ..SvgOptions::default()
    };
    let drawing = compile_svg(bytes, &options).ok()?;
    let side = side.clamp(1, MAX_SVG_SIDE);
    let _share = super::budget::take(u64::from(side) * u64::from(side) * 8);
    let (width, height, own, pixels) = render_compiled_svg_pixmap(&drawing, side, &options).ok()?;
    let size = own.map(|side| (side.round() as u32).max(1));
    Some(Picture {
        pixels: Pixels::new(width, height, pixels.into_straight_rgba())?,
        size,
    })
}

/// A picture inside the drawing.
fn inside(bytes: &[u8]) -> Option<DecodedRaster> {
    // Its memory is part of the drawing's share: it is small, or made small at once.
    let raw = super::read(bytes, INSIDE)?;
    let [width, height] = raw.size;
    Some(DecodedRaster {
        width,
        height,
        rgba: raw.rgba,
    })
}
