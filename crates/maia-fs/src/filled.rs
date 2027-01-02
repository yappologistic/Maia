//! Whether a folder has something in it, for icons that show it.

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};

use maia_base::files::is_elsewhere;
use maia_base::{Wake, mounts};

use crate::learn::Learned;

/// Entries looked at in one folder. One that has only hidden ones up to here counts as empty.
const MOST: usize = 256;

/// Folders with something in them that is not hidden, as far as they were looked into. `wake` is
/// called as more are.
pub fn filled(wake: Wake) -> Learned<()> {
    Learned::new("filled folders", read, wake)
}

fn read(path: &Path) -> Option<()> {
    let tops: Vec<PathBuf> = mounts::all().into_iter().map(|it| it.path).collect();
    look(path, &tops, is_elsewhere)
}

/// Looks into `path` unless that would do more than read a disk. At one of `tops` another drive
/// begins, and macOS asks the person before a program looks into one that comes and goes or is on the
/// network. Of a folder that `is_away` a service on the network would fetch what is in it.
fn look(path: &Path, tops: &[PathBuf], is_away: fn(&Metadata) -> bool) -> Option<()> {
    if tops.iter().any(|top| top == path) || is_away(&fs::metadata(path).ok()?) {
        return None;
    }
    let mut entries = fs::read_dir(path).ok()?.take(MOST).flatten();
    let is_seen = |entry: fs::DirEntry| !entry.file_name().as_encoded_bytes().starts_with(b".");
    entries.any(is_seen).then_some(())
}

#[cfg(test)]
mod tests {
    use maia_testkit::{TempFolder, fill};

    use super::*;

    #[test]
    fn what_is_hidden_does_not_fill_a_folder() {
        let folder = TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        fill(
            folder.path(),
            &["empty/", "secret/.hidden", "full/.hidden", "full/a.txt"],
        );
        let found = ["empty", "secret", "full", "full/a.txt", "gone"].map(|name| read(&at(name)));
        assert_eq!(found, [None, None, Some(()), None, None]);
    }
    #[test]
    fn neither_another_drive_nor_what_is_not_on_this_computer_is_looked_into() {
        let folder = TempFolder::new();
        fill(folder.path(), &["drive/inner/a.txt"]);
        let drive = folder.path().join("drive");
        let tops = [drive.clone()];
        let here = |_: &Metadata| false;
        assert_eq!(look(&drive, &[], here), Some(()));
        assert_eq!(look(&drive, &tops, here), None);
        // Whoever sees what is in the drive has opened it, and was asked then.
        assert_eq!(look(&drive.join("inner"), &tops, here), Some(()));
        assert_eq!(look(&drive, &[], |_| true), None);
    }
}
