//! GIF: its first picture, on the canvas it says.

use rune_codecs::DecodeLimits;
use rune_codecs::gif::GifDecoder;

use super::Raw;
use super::scale::Rows;
use crate::pixels::PIXEL;

/// Reads the first picture of a GIF so that it fits a square of `most`.
pub(super) fn decode(bytes: &[u8], most: u32, limits: DecodeLimits) -> Option<Raw> {
    let mut decoder = GifDecoder::new(bytes, limits).ok()?;
    let (width, height) = (decoder.info().width, decoder.info().height);
    let mut frame = Vec::new();
    let place = decoder.next_frame_into(&mut frame).ok()??;
    let mut pixels = frame.chunks_exact(usize::from(place.width) * PIXEL);
    let mut rows = Rows::new([u32::from(width), u32::from(height)], most);
    let mut row = vec![0; usize::from(width) * PIXEL];
    let left = usize::from(place.left) * PIXEL;
    for line in 0..height {
        row.fill(0);
        if line >= place.top
            && let Some(pixels) = pixels.next()
        {
            let seen = row.get_mut(left..).unwrap_or_default();
            seen.iter_mut()
                .zip(pixels)
                .for_each(|(to, &from)| *to = from);
        }
        rows.push(&row);
    }
    let (rgba, size) = rows.finish();
    Some(Raw::plain(rgba, size))
}
