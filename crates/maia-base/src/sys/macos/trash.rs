//! The Trash, which only the system puts things in.

use std::io;
use std::path::{Path, PathBuf};

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSError, NSFileManager, NSURL};

/// Puts each of `paths` in the Trash, and says where in it that is. A link goes itself. What
/// cannot go there stays where it is. The error is of kind `Unsupported` when its disk has no
/// Trash.
pub fn throw(paths: &[PathBuf]) -> Vec<io::Result<Option<PathBuf>>> {
    paths.iter().map(|path| one(path)).collect()
}

fn one(path: &Path) -> io::Result<Option<PathBuf>> {
    autoreleasepool(|_| {
        let bad = || io::Error::from(io::ErrorKind::InvalidFilename);
        let url = NSURL::from_file_path(path).ok_or_else(bad)?;
        let mut there = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut there))
            .map_err(|error| told(&error))?;
        Ok(there.and_then(|there| there.to_file_path()))
    })
}

/// An error of the system as one of the standard library.
fn told(error: &NSError) -> io::Error {
    let kind = match error.code() {
        // The names that the system has for these end so too.
        4 | 260 => io::ErrorKind::NotFound,
        257 | 513 => io::ErrorKind::PermissionDenied,
        642 => io::ErrorKind::ReadOnlyFilesystem,
        3328 => io::ErrorKind::Unsupported,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, error.localizedDescription().to_string())
}
