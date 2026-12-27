//! Searching the text of a project's files: plain text, whole words, match case or a regular
//! expression, limited to file types and globs.
//!
//! What the project's `.gitignore`s leave out, hidden files and binary ones are passed over
//! unless asked for. Matches come grouped by file, in path order, with the lines around each.
//! Colouring the lines is left to whoever shows them: [`read_text`] gives the same text.

mod lines;
mod literals;
mod matcher;
mod search;

pub use lines::{Hit, TODO_TAGS, hits_in, todo_tag};
pub use matcher::{Matcher, Span};
pub use search::{FileHits, Place, Search, read_text};

/// A search stops once it has this many matching lines. More than a person reads, and a letter
/// typed alone matches nearly every line there is.
pub const MAX_MATCHES: usize = 2000;
/// Lines kept for one file; the rest are counted.
pub const PER_FILE: usize = 100;
/// Bigger files are passed over: generated bundles and dumps of data, not code.
pub const MAX_BYTES: usize = 8 << 20;

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// The text or the expression.
    pub text: String,
    /// Tell capitals from small letters.
    pub case: bool,
    /// Whole words only.
    pub word: bool,
    /// `text` is a regular expression.
    pub regex: bool,
    /// List TODO, FIXME, HACK and XXX comments; `text`, when there is one, narrows them.
    pub todo: bool,
    /// File types and globs, as [`FileFilter`](crate::rules::FileFilter) reads them.
    pub files: String,
    /// Ignored, hidden and binary files too.
    pub all: bool,
}
