//! Reading pictures: PNG, JPEG, WebP, GIF, BMP, icon files and SVG, made as large as they are
//! shown and no larger.
//!
//! Files come from anywhere, so a picture's size is read from its header and refused there when
//! it is beyond reason, before any memory is taken for it.

mod bmp;
mod budget;
mod encode;
mod gif;
pub(crate) mod header;
mod ico;
mod jpeg;
mod png;
pub(crate) mod pnm;
mod profile;
pub(crate) mod scale;
mod svg;
#[cfg(test)]
mod tests;
mod turn;
mod webp;

use std::fs::File;
use std::io::Read;
use std::path::Path;

use maia_base::files;

use crate::exif::{self, Turn};
use crate::pixels::Pixels;
use header::Format;

pub use encode::encode_png;
pub(crate) use encode::words;
pub use header::size;
pub use svg::{draw, is_drawing, load as load_drawing};

/// The largest picture that is read, in pixels: a page scanned finely, a panorama of a phone.
const MOST_PIXELS: u64 = 100_000_000;
/// What a decoder may take for one picture: its pixels, and as much again for reading.
const MOST_BYTES: usize = 900 << 20;
/// The largest file that is read.
const LARGEST_FILE: u64 = 512 << 20;
/// How much of a file is looked at first. It holds the size and the small picture of a camera.
const START: u64 = 128 << 10;

/// A picture ready to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Its pixels, turned the right way up and at most as large as was asked for.
    pub pixels: Pixels,
    /// How large the original is, turned the same way.
    pub size: [u32; 2],
}

/// Whether the extension is one of a picture read here.
pub fn is_picture(extension: &str) -> bool {
    const KNOWN: [&str; 8] = ["png", "jpg", "jpeg", "jfif", "gif", "bmp", "webp", "ico"];
    KNOWN
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// Reads the picture at `path` so that it fits a square of `most` pixels. It never grows.
pub fn load(path: &Path, most: u32) -> Option<Picture> {
    let mut file = files::open_plain(path)?;
    let length = file.metadata().ok()?.len();
    if length > LARGEST_FILE {
        return None;
    }
    let mut bytes = Vec::with_capacity(length.min(START) as usize + 1);
    read_more(&mut file, &mut bytes, START)?;
    if let Some(picture) = preview(&bytes, most) {
        return Some(picture);
    }
    // Refused by its header, a file is not read to its end.
    if size(&bytes).is_some_and(|size| !allowed(size)) {
        return None;
    }
    bytes.reserve_exact((length.saturating_sub(bytes.len() as u64)) as usize + 1);
    read_more(&mut file, &mut bytes, LARGEST_FILE)?;
    decode(&bytes, most)
}

fn read_more(file: &mut File, bytes: &mut Vec<u8>, most: u64) -> Option<()> {
    file.take(most).read_to_end(bytes).ok().map(|_| ())
}

/// Reads a picture in memory so that it fits a square of `most` pixels.
pub fn decode(bytes: &[u8], most: u32) -> Option<Picture> {
    // Refused before its cost is counted, which has no meaning for a size beyond all reason.
    let size = size(bytes).filter(|size| allowed(*size))?;
    let _share = budget::take(cost(bytes, size, most));
    finished(read(bytes, most)?, size)
}

fn finished(raw: Raw, stored: [u32; 2]) -> Option<Picture> {
    let [width, height] = raw.size;
    Some(Picture {
        pixels: Pixels::new(width, height, raw.rgba)?,
        size: raw.turn.size(stored),
    })
}

/// What a decoder made of a file.
pub(crate) struct Raw {
    pub(crate) rgba: Vec<u8>,
    pub(crate) size: [u32; 2],
    turn: Turn,
    profile: Vec<u8>,
}

impl Raw {
    fn plain(rgba: Vec<u8>, size: [u32; 2]) -> Self {
        Self {
            rgba,
            size,
            turn: Turn::Upright,
            profile: vec![],
        }
    }

    /// Right in colour and the right way up. `turn` still says how it was turned.
    fn put_right(mut self) -> Self {
        if let Some(profile) = profile::ToSrgb::new(&self.profile) {
            profile.apply(&mut self.rgba);
        }
        (self.rgba, self.size) = turn::turn(self.rgba, self.size, self.turn);
        self
    }
}

/// Whether a picture of this size is read at all.
fn allowed(size: [u32; 2]) -> bool {
    let [width, height] = size.map(u64::from);
    width > 0 && height > 0 && width * height <= MOST_PIXELS && width.max(height) <= 1 << 17
}

/// What reading a picture takes in memory.
fn cost(bytes: &[u8], size: [u32; 2], most: u32) -> u64 {
    let pixels = |[width, height]: [u32; 2]| u64::from(width) * u64::from(height) * 4;
    let made = pixels(scale::fit(size, most));
    match header::format(bytes) {
        Some(Format::Jpeg) => jpeg::read(bytes).map_or(made, |(frame, _)| jpeg::cost(&frame, most)),
        // These come row by row, but for a PNG stored in passes.
        Some(Format::Png) if bytes.get(28) == Some(&0) => made,
        Some(Format::Bmp | Format::Pnm | Format::Ico) | None => made,
        Some(Format::Png | Format::Webp | Format::Gif) => made + pixels(size),
    }
}

/// Reads a picture that has to be whole: one of a cache, which may have been cut short.
pub(crate) fn decode_whole_png(bytes: &[u8], limit: u32) -> Option<Pixels> {
    let [width, height] = size(bytes)?;
    if header::format(bytes) != Some(Format::Png) || width > limit || height > limit {
        return None;
    }
    let limits = rune_codecs::DecodeLimits::new(limit, limit, MOST_PIXELS, MOST_BYTES);
    let whole = rune_codecs::png::decode_rgba8(bytes, limits).ok()?;
    Pixels::new(width, height, whole.pixels)
}

/// Reads a picture without asking for memory first.
fn read(bytes: &[u8], most: u32) -> Option<Raw> {
    if !allowed(size(bytes)?) {
        return None;
    }
    let most = most.max(1);
    let codecs = rune_codecs::DecodeLimits::new(1 << 17, 1 << 17, MOST_PIXELS, MOST_BYTES);
    let raw = match header::format(bytes)? {
        Format::Png => png::decode(bytes, most, codecs),
        Format::Jpeg => jpeg(bytes, most),
        Format::Webp => {
            let limits = rune_webp::DecodeLimits::new(1 << 14, 1 << 14, MOST_PIXELS, MOST_BYTES);
            webp::decode(bytes, most, limits)
        }
        Format::Gif => gif::decode(bytes, most, codecs),
        Format::Bmp => bmp::decode(bytes, most),
        Format::Ico => ico::decode(bytes, most, codecs),
        Format::Pnm => pnm::decode(bytes, most).map(|(raw, _)| raw),
    };
    raw.map(Raw::put_right)
}

fn jpeg(bytes: &[u8], most: u32) -> Option<Raw> {
    let (_, notes) = jpeg::read(bytes)?;
    let decoded = jpeg::decode(bytes, most)?;
    Some(Raw {
        rgba: decoded.rgba,
        size: decoded.size,
        turn: notes.exif.map(exif::parse).unwrap_or_default().turn,
        profile: decoded.profile,
    })
}

/// The small picture that a camera puts into a photo, when it is as large as what is asked for
/// and of the same shape: some programs cut a photo and leave the old one in it.
fn preview(start: &[u8], most: u32) -> Option<Picture> {
    if header::format(start)? != Format::Jpeg {
        return None;
    }
    let (frame, mut notes) = jpeg::read(start)?;
    let block = notes.exif?;
    let small = exif::thumbnail(block)?;
    let stored = [frame.width, frame.height];
    let [width, height] = size(small)?;
    let wanted = scale::fit(stored, most);
    let shape = |[width, height]: [u32; 2]| f64::from(width) / f64::from(height);
    let same = (shape([width, height]) / shape(stored) - 1.0).abs() < 0.015;
    if wanted == stored || width < wanted[0] || height < wanted[1] || !same {
        return None;
    }
    let decoded = jpeg::decode(small, most)?;
    let raw = Raw {
        rgba: decoded.rgba,
        size: decoded.size,
        turn: exif::parse(block).turn,
        profile: notes.profile(),
    };
    finished(raw.put_right(), stored)
}

/// The plain formats that tools write to a pipe, made to fit a square of `most`, and what
/// follows the picture.
pub(crate) fn decode_plain(bytes: &[u8], most: u32) -> Option<(Pixels, &[u8])> {
    let (raw, rest) = pnm::decode(bytes, most)?;
    let [width, height] = raw.size;
    Some((Pixels::new(width, height, raw.rgba)?, rest))
}
