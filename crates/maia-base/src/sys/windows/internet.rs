//! What came from the internet has a stream beside its content that says from where. Windows asks
//! before it runs a program that has one, and Office opens a document only to be read.

use std::fs::Metadata;
use std::io;
use std::path::Path;

use super::{streams, wide};

const NAME: &str = "Zone.Identifier";
/// It is a few lines, two addresses among them.
const LONGEST: u64 = 64 << 10;

#[derive(Debug)]
pub(crate) struct Mark(Vec<u8>);

pub(crate) fn mark_of(file: &Path) -> io::Result<Option<Mark>> {
    // A link has streams of its own.
    let file = wide::whole(file)?;
    let file = file.canonicalize().unwrap_or(file);
    Ok(streams::read(&file, NAME, LONGEST)?.map(Mark))
}

/// Nothing asks about a folder.
pub(crate) fn has_marks(about: &Metadata) -> bool {
    about.is_file()
}

impl Mark {
    /// A disk without streams has nothing that could be marked.
    pub(crate) fn give(&self, to: &Path) -> io::Result<()> {
        streams::write(to, NAME, &self.0).map(drop)
    }
}
