//! The Trash, which only the system puts things in.

use std::io;
use std::path::{Path, PathBuf};

use objc2::rc::autoreleasepool;
use objc2_foundation::{
    NSError, NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask, NSURL,
};

/// Puts each of `paths` in the Trash, and says where in it that is. A link goes itself. What
/// cannot go there stays where it is. The error is of kind `Unsupported` when its disk has no
/// Trash.
pub fn throw(paths: &[PathBuf]) -> Vec<io::Result<PathBuf>> {
    paths.iter().map(|path| one(path)).collect()
}

/// Whether the disk of `path` has no Trash and can have none.
///
/// The Trash of a disk is made when something is first thrown away there, and until then the system
/// says that there is none. So a disk that seems to have none is asked to make it, as it would for
/// the first file: an empty hidden folder may be left there.
pub fn is_missing(path: &Path) -> bool {
    let is_unsupported = |make: bool| {
        folder_of(path, make).is_err_and(|error| error.kind() == io::ErrorKind::Unsupported)
    };
    is_unsupported(false) && is_unsupported(true)
}

/// Asks for the Trash of the disk of `path`, and has it made when there is none and `make` is set.
fn folder_of(path: &Path, make: bool) -> io::Result<()> {
    autoreleasepool(|_| {
        let bad = || io::Error::from(io::ErrorKind::InvalidFilename);
        let url = NSURL::from_file_path(path).ok_or_else(bad)?;
        NSFileManager::defaultManager()
            .URLForDirectory_inDomain_appropriateForURL_create_error(
                NSSearchPathDirectory::TrashDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                Some(&url),
                make,
            )
            .map(drop)
            .map_err(|error| told(&error))
    })
}

fn one(path: &Path) -> io::Result<PathBuf> {
    autoreleasepool(|_| {
        let bad = || io::Error::from(io::ErrorKind::InvalidFilename);
        let url = NSURL::from_file_path(path).ok_or_else(bad)?;
        let mut there = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut there))
            .map_err(|error| told(&error))?;
        let there = there.and_then(|there| there.to_file_path());
        there
            .ok_or_else(|| io::Error::other("macOS did not say where it is now: look in the Trash"))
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::tool::Tools;

    fn hdiutil(words: &[&str], last: &[&Path]) {
        let tool = Tools::system().tool("hdiutil").unwrap();
        let answer = tool.args(words).args(last).run().unwrap();
        assert!(answer.ok(), "{}", answer.complaint);
    }

    /// With the Trash of this very computer, so only where that is thrown away afterwards.
    #[test]
    fn a_disk_with_no_trash_loses_nothing() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        let folder = std::env::temp_dir().join(format!("maia-image-{}", std::process::id()));
        let (image, disk) = (folder.join("small.dmg"), folder.join("disk"));
        fs::create_dir_all(&disk).unwrap();
        let make = [
            "create", "-size", "8m", "-fs", "MS-DOS", "-volname", "SMALL",
        ];
        hdiutil(&make, &[&image]);
        hdiutil(&["attach", "-nobrowse", "-mountpoint"], &[&disk, &image]);
        let path = disk.join("precious.txt");
        fs::write(&path, "precious").unwrap();
        let gone = disk.join("not there");
        let is_missing = is_missing(&path);
        let mut done = throw(&[path.clone(), gone]);
        let missing = done.pop().unwrap().unwrap_err();
        let thrown = done.pop().unwrap();
        // What is said before something is replaced has to hold, one way and the other.
        assert_eq!(is_missing, thrown.is_err(), "{thrown:?}");
        let at = match thrown {
            Ok(there) => there,
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::Unsupported, "{error}");
                path
            }
        };
        let left = fs::read(&at);
        hdiutil(&["detach", "-force"], &[&disk]);
        assert_eq!(left.unwrap(), b"precious", "{}", at.display());
        assert_eq!(missing.kind(), io::ErrorKind::NotFound, "{missing}");
        fs::remove_dir_all(folder).unwrap();
    }
}
