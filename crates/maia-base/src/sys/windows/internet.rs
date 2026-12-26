//! What came from the internet has a stream beside its content that says from where. Windows asks
//! before it runs a program that has one, and Office opens a document only to be read.

use std::ffi::OsString;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::FILE_WRITE_ATTRIBUTES;

/// It is a few lines, two addresses among them.
const LONGEST: u64 = 64 << 10;

#[derive(Debug)]
pub(crate) struct Mark(Vec<u8>);

fn stream(file: &Path) -> PathBuf {
    let mut stream = OsString::from(file);
    stream.push(":Zone.Identifier");
    stream.into()
}

/// Whether that is what a disk without streams says, which takes the name for a wrong one.
fn has_no_streams(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidFilename | io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
    )
}

pub(crate) fn mark_of(file: &Path) -> io::Result<Option<Mark>> {
    // A link has streams of its own.
    let file = file.canonicalize().unwrap_or_else(|_| file.into());
    let stream = match File::open(stream(&file)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound || has_no_streams(&error) => {
            return Ok(None);
        }
        stream => stream?,
    };
    let mut mark = Vec::new();
    stream.take(LONGEST).read_to_end(&mut mark)?;
    Ok(Some(Mark(mark)))
}

/// Nothing asks about a folder.
pub(crate) fn has_marks(about: &Metadata) -> bool {
    about.is_file()
}

impl Mark {
    pub(crate) fn give(&self, to: &Path) -> io::Result<()> {
        // Held open, so that the stream is not taken for a new file should this one go meanwhile.
        let mut options = OpenOptions::new();
        let file = options.access_mode(FILE_WRITE_ATTRIBUTES.0).open(to)?;
        let modified = std::fs::symlink_metadata(to)?.modified()?;
        let mut options = OpenOptions::new();
        // Cut to its length and not made anew, which would be a new file to the system, with the
        // attributes of one.
        let options = options.write(true).create(true).truncate(false);
        let written = options.open(stream(to)).and_then(|mut stream| {
            stream.set_len(self.0.len() as u64)?;
            stream.write_all(&self.0)
        });
        match written {
            Err(error) if has_no_streams(&error) => Ok(()),
            // Its content did not change.
            done => done.and_then(|()| file.set_modified(modified)),
        }
    }
}
