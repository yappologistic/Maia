//! A folder for the files of one test.

use std::path::{Path, PathBuf};

use maia_testkit::TempFolder;

/// It goes when the test ends.
pub(crate) struct Folder(TempFolder);

impl Folder {
    pub(crate) fn new() -> Self {
        Self(TempFolder::new())
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    /// Where `name` is or would be, with the folders above it made.
    pub(crate) fn at(&self, name: &str) -> PathBuf {
        let path = self.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }

    pub(crate) fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.at(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// The names of what is right in it, sorted.
    pub(crate) fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.path()).unwrap();
        let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
        let mut names: Vec<_> = entries
            .map(|entry| name(entry).into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// Waits until `done` gives something, for ten seconds at most.
pub(crate) fn wait_for<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let begun = std::time::Instant::now();
    loop {
        if let Some(value) = done() {
            return value;
        }
        assert!(begun.elapsed().as_secs() < 10, "waited in vain: {what}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}
