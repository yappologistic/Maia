//! Small pictures of files: made once, shared with the other programs of the desktop, and kept
//! in memory while they are on the screen.

mod cache;
mod cover;
mod external;
mod make;
mod md5;
mod scratch;
mod service;
#[cfg(test)]
mod tests;

pub use make::{Maker, Sources, TypeOf};
pub use service::{Thumbnail, Thumbnails, USUAL_BUDGET, Wanted, side_for};

pub(crate) use external::Surroundings;
pub(crate) use make::is_its_fault;
pub(crate) use md5::md5_hex;
#[cfg(test)]
pub(crate) use scratch::Scratch;
