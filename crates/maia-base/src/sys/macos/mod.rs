//! macOS.

pub(crate) mod attributes;
pub mod can;
pub(crate) mod cloud;
pub(crate) mod confine;
pub(crate) mod copying;
pub(crate) mod dates;
pub mod desktop;
pub mod digest;
pub mod extents;
pub(crate) mod folder;
pub mod icons;
pub(crate) mod internet;
pub(crate) mod known;
pub(crate) mod letters;
pub mod memory;
pub(crate) mod mounts;
pub mod peer;
pub(crate) mod people;
pub(crate) mod places;
pub(crate) mod process;
pub mod programs;
pub mod random;
pub mod terminal;
pub mod trash;
pub(crate) mod watch;
mod words;

pub(crate) use super::unix::{clock, disk, output};
pub use super::unix::{network, pipes, signals};

/// Where the number of the last error is.
///
/// # Safety
///
/// It belongs to the thread that asks, and must not be given to another one.
pub(crate) unsafe fn errno() -> *mut libc::c_int {
    // SAFETY: it only answers with an address that is valid for the life of the thread.
    unsafe { libc::__error() }
}
