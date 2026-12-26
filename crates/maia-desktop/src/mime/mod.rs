//! What a file is, which applications open it, and starting them, as the desktop's own
//! specifications have it: shared MIME info, desktop entries, MIME application lists.

mod applications;
mod defaults;
mod entry;
mod exec;
mod launch;
mod magic;
mod terminal;
#[cfg(test)]
mod tests;
mod types;

pub use applications::{Applications, Catalogue};
pub use defaults::{current_default, set_default};
pub use entry::Application;
#[cfg(test)]
pub(crate) use entry::Entry;
#[cfg(test)]
pub(crate) use exec::commands;
pub use launch::{Described, Launcher};
pub use terminal::held;
pub use types::{Shape, Types, short_kind};

/// The type of folders.
pub const FOLDER: &str = "inode/directory";
/// The type of what nothing is known about.
pub const UNKNOWN: &str = "application/octet-stream";
