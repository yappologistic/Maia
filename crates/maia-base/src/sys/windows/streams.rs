//! More content of a file under names of its own, which goes where the file goes.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES,
};

use super::wide;

/// Its path. `file` is whole, or the stream would be that of another file where its name ends in a
/// dot.
fn stream(file: &Path, name: &str) -> PathBuf {
    let mut stream = OsString::from(file);
    stream.push(":");
    stream.push(name);
    stream.into()
}

/// Whether that is what a disk without streams says, which takes the name for a wrong one.
fn has_none(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidFilename | io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
    )
}

/// The beginning of the stream `name` of `file`, `most` bytes of it. `None` when it has no such
/// stream, or its disk has none at all.
pub fn read(file: &Path, name: &str, most: u64) -> io::Result<Option<Vec<u8>>> {
    // A path that ends in a root has no name that a stream could follow.
    if file.file_name().is_none() {
        return Ok(None);
    }
    let stream = match File::open(stream(&wide::whole(file)?, name)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound || has_none(&error) => {
            return Ok(None);
        }
        stream => stream?,
    };
    let mut content = Vec::new();
    stream.take(most).read_to_end(&mut content)?;
    Ok(Some(content))
}

/// Has the stream `name` of `file` hold `content`. When the file changed stays as it was: what
/// is in it did not. False when its disk has no streams.
pub fn write(file: &Path, name: &str, content: &[u8]) -> io::Result<bool> {
    if file.file_name().is_none() {
        return Ok(false);
    }
    let file = &wide::whole(file)?;
    // Held open, so that the stream is not taken for a new file should this one go meanwhile.
    let mut options = OpenOptions::new();
    let options = options
        .access_mode((FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES).0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    let held = options.open(file)?;
    let modified = held.metadata()?.modified()?;
    // Cut to its length and not made anew, which would be a new file to the system, with the
    // attributes of one.
    let mut options = OpenOptions::new();
    let options = options.write(true).create(true).truncate(false);
    let written = options.open(stream(file, name)).and_then(|mut stream| {
        stream.set_len(content.len() as u64)?;
        stream.write_all(content)
    });
    match written {
        Err(error) if error.kind() == io::ErrorKind::NotFound || has_none(&error) => Ok(false),
        done => done
            .and_then(|()| held.set_modified(modified))
            .map(|()| true),
    }
}
