//! What a file is, which programs open it, and starting them.

mod known;
mod magic;
mod types;

pub use crate::sys::programs::{Application, Applications, Catalogue, Described, Launcher};
pub use types::{Shape, Types, short_kind};

/// The type of folders.
pub const FOLDER: &str = "inode/directory";
/// The type of what nothing is known about.
pub const UNKNOWN: &str = "application/octet-stream";
