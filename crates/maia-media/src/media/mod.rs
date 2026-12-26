//! Films, music and PDF pages, through the programs of the desktop: FFmpeg's `ffprobe`, `ffmpeg`
//! and `ffplay`, and Poppler's `pdfinfo` and `pdftoppm`, or what the system has for pages. Maia carries no decoder for them, and a
//! damaged file harms a program that has nothing else to do.

mod pdf;
mod player;
mod probe;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::Path;

pub use pdf::Pdf;
pub use player::Player;
pub use probe::{Probe, parse_probe, probe};

/// A path as FFmpeg reads it for sure as one: in others it looks for a protocol before a colon
/// and for an option behind a dash.
pub(crate) fn address(path: &Path) -> OsString {
    let mut address = OsString::from("file:");
    address.push(path);
    address
}
