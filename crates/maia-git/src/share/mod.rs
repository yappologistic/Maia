//! Handing a project's files to someone: their text as Markdown for a chat or a review, links
//! to them on the project's website, and lines for its `.gitignore`.

mod blocks;
mod ignore;
mod links;

pub use blocks::{Blocks, Left, code_blocks, files_of_git};
pub use ignore::{Ignored, ignore, line_for, line_for_extension, shared_extension};
pub use links::{Links, Place, links};
