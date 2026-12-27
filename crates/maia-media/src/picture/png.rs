//! PNG, row by row.

use rune_codecs::png::{PngStreamReader, decode_rgba8};
use rune_codecs::{AlphaMode, DecodeLimits};

use super::Raw;
use super::scale::{Rows, shrink};
use crate::exif;
use crate::pixels::PIXEL;

/// Reads a PNG so that it fits a square of `most`.
pub(super) fn decode(bytes: &[u8], most: u32, limits: DecodeLimits) -> Option<Raw> {
    // One stored in seven passes has no rows to give.
    let Ok(mut reader) = PngStreamReader::new(bytes, limits) else {
        let whole = decode_rgba8(bytes, limits).ok()?;
        let info = &whole.info;
        let profile = info.icc_profile().map(<[u8]>::to_vec).unwrap_or_default();
        let turn = turn(info.exif.as_deref());
        let (rgba, size) = shrink(whole.pixels, [info.width, info.height], most);
        return Some(Raw {
            rgba,
            size,
            turn,
            profile,
        });
    };
    let info = reader.info();
    let size = [info.width, info.height];
    let profile = info.icc_profile().map(<[u8]>::to_vec).unwrap_or_default();
    let turn = turn(info.exif.as_deref());
    let mut row = vec![0; size[0] as usize * PIXEL];
    let mut rows = Rows::new(size, most);
    let mut came = false;
    // A damaged file is shown as far as it goes.
    while let Ok(true) = reader.next_row_rgba8(AlphaMode::Straight, &mut row) {
        rows.push(&row);
        came = true;
    }
    let (rgba, size) = rows.finish();
    came.then_some(Raw {
        rgba,
        size,
        turn,
        profile,
    })
}

fn turn(block: Option<&[u8]>) -> exif::Turn {
    block.map(exif::parse).unwrap_or_default().turn
}
