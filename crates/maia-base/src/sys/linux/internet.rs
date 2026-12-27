//! No program is asked about here, wherever it came from: a file has to be made one first.

use std::fs::Metadata;
use std::io;
use std::path::Path;

/// There is none.
#[derive(Debug)]
pub(crate) enum Mark {}

#[expect(clippy::unnecessary_wraps, reason = "the other systems ask the disk")]
pub(crate) fn mark_of(_: &Path) -> io::Result<Option<Mark>> {
    Ok(None)
}

pub(crate) fn has_marks(_: &Metadata) -> bool {
    false
}

impl Mark {
    pub(crate) fn give(&self, _: &Path) -> io::Result<()> {
        match *self {}
    }
}
