//! What a file is, which programs open it, and starting them.

mod magic;
mod types;

pub use crate::sys::programs::{
    Application, Applications, Catalogue, Described, Launcher, current_default, held, set_default,
};
pub use types::{Shape, Types, short_kind};

/// The type of folders.
pub const FOLDER: &str = "inode/directory";
/// The type of what nothing is known about.
pub const UNKNOWN: &str = "application/octet-stream";
