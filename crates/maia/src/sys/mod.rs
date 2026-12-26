//! What the window says of a file that differs between systems. Every system has the same functions.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

#[cfg(any(test, feature = "pictures"))]
pub use system::make_runnable;
pub use system::{more, owned, rights};

/// Whose a file is, and what they may do with it. All of it is nothing where files have no such
/// things, see [`PERMISSIONS`](maia_base::can::PERMISSIONS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owned {
    pub mode: u32,
    pub owner: u32,
    pub group: u32,
}
