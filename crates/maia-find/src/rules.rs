//! Patterns over names and paths: globs, the ignore rules of git, and the file filter of a search.

mod filter;
mod glob;
mod ignore;

pub use filter::FileFilter;
pub use glob::Glob;
pub(crate) use ignore::above;
pub use ignore::{Ignore, Rules};
