//! The Trash, which only the system puts things in.

use std::io;
use std::path::{Path, PathBuf};

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSError, NSFileManager, NSURL};

use crate::folder::Medium;

/// Puts each of `paths` in the Trash, and says where in it that is. A link goes itself. What
/// cannot go there stays where it is. The error is of kind `Unsupported` when its disk has no
/// Trash.
pub fn throw(paths: &[PathBuf]) -> Vec<io::Result<PathBuf>> {
    paths.iter().map(|path| one(path)).collect()
}

/// Whether the disk of `path` is taken to have no Trash: it is on another computer.
///
/// The system cannot be asked. It says that a disk has none, also when it may make one, and makes
/// it all the same with the first file that is thrown away there.
pub fn is_missing(path: &Path) -> bool {
    Medium::of(path).is_ok_and(|medium| medium != Medium::Local)
}

/// The Finder sees by itself what leaves its Trash.
pub fn tell() {}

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
    use std::time::{Duration, Instant};
    use std::{fs, thread};

    use super::*;
    use crate::tool::{Answer, Tools};

    fn asked(words: &[&str], last: &[&Path]) -> Answer {
        let tool = Tools::system().tool("hdiutil").unwrap();
        tool.args(words).args(last).run().unwrap()
    }

    fn hdiutil(words: &[&str], last: &[&Path]) -> String {
        let answer = asked(words, last);
        assert!(answer.ok(), "{}", answer.complaint);
        String::from_utf8(answer.out).unwrap()
    }

    /// Takes `disk` out. The system looks at a new disk by itself, and it is busy for as long.
    fn take_out(disk: &Path) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let answer = asked(&["detach", "-force"], &[disk]);
            if answer.ok() {
                return;
            }
            assert!(Instant::now() < end, "{}", answer.complaint);
            thread::sleep(Duration::from_millis(500));
        }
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
        let attached = hdiutil(&["attach", "-nobrowse", "-mountpoint"], &[&disk, &image]);
        // By its own name it is found also when only its folder is let go of.
        let mut words = attached.split_whitespace();
        let device = words.find(|word| word.starts_with("/dev/")).unwrap();
        let path = disk.join("precious.txt");
        fs::write(&path, "precious").unwrap();
        let gone = disk.join("not there");
        let is_missing = is_missing(&path);
        let mut done = throw(&[path.clone(), gone]);
        let missing = done.pop().unwrap().unwrap_err();
        let thrown = done.pop().unwrap();
        // Nobody is told that something will be gone which then is not.
        assert!(!is_missing || thrown.is_err(), "{thrown:?}");
        let at = match thrown {
            Ok(there) => there,
            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::Unsupported, "{error}");
                path
            }
        };
        assert_eq!(fs::read(&at).unwrap(), b"precious", "{}", at.display());
        assert_eq!(missing.kind(), io::ErrorKind::NotFound, "{missing}");
        take_out(Path::new(device));
        fs::remove_dir_all(folder).unwrap();
    }
}
