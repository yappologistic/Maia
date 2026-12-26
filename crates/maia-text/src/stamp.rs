//! Whether a file is still the one that was read.

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use maia_base::files::open_plain;
use maia_base::folder::Id;

/// What a file was when it was read: which one, how long, and when it was written last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stamp {
    file: Id,
    size: u64,
    written: Option<SystemTime>,
}

impl Stamp {
    /// The stamp of an open file.
    pub fn of(file: &File) -> io::Result<Self> {
        let about = file.metadata()?;
        Ok(Self {
            file: Id::of(file)?,
            size: about.len(),
            written: about.modified().ok(),
        })
    }

    /// The stamp of the file at `path`, links followed.
    pub fn at(path: &Path) -> io::Result<Self> {
        Self::of(&open_plain(path).ok_or(io::ErrorKind::NotFound)?)
    }

    /// Its length in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether both are of the same file, whatever was written to it.
    pub fn is_same_file(&self, other: &Self) -> bool {
        self.file == other.file
    }
}
