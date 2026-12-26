//! WebP: a still picture, or the first of a moving one.

use rune_webp::{DecodeLimits, decode_first_frame_rgba8, decode_info};

use super::Raw;
use super::scale::shrink;
use crate::exif;

/// Reads a WebP so that it fits a square of `most`.
pub(super) fn decode(bytes: &[u8], most: u32, limits: DecodeLimits) -> Option<Raw> {
    let info = decode_info(bytes, limits).ok()?;
    let turn = info
        .exif
        .as_deref()
        .map(exif::parse)
        .unwrap_or_default()
        .turn;
    let rgba = decode_first_frame_rgba8(bytes, [0; 4], limits).ok()?;
    let (rgba, size) = shrink(rgba, [info.width, info.height], most);
    Some(Raw {
        rgba,
        size,
        turn,
        profile: info.icc_profile.unwrap_or_default(),
    })
}
