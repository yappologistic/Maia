//! Whether a folder has something in it, for icons that show it.

use std::fs;
use std::path::Path;

use maia_base::Wake;

use crate::learn::Learned;

/// Entries looked at in one folder. One that has only hidden ones up to here counts as empty.
const MOST: usize = 256;

/// Folders with something in them that is not hidden, as far as they were looked into. `wake` is
/// called as more are.
pub fn filled(wake: Wake) -> Learned<()> {
    Learned::new("filled folders", read, wake)
}

fn read(path: &Path) -> Option<()> {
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
}
