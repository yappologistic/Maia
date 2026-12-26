//! What the tests of several modules need.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_testkit::{TempFolder, stand_in};
pub(crate) use maia_testkit::{is_private, is_running};

use crate::pixels::Pixels;

/// A folder for one test, removed with everything in it when dropped.
pub(crate) struct Folder(TempFolder);

impl Folder {
    pub(crate) fn new() -> Self {
        Self(TempFolder::new())
    }

    /// Writes a file in it, with the folders on the way.
    pub(crate) fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    /// Makes a program in its folder `bin` that does what `text` says to the shell.
    pub(crate) fn program(&self, name: &str, text: &str) -> PathBuf {
        stand_in(&self.join("bin"), name, text)
    }
}

/// A path as the shell writes it on every system.
pub(crate) fn shell(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

impl std::ops::Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        self.0.path()
    }
}

/// One of the files in `samples`.
pub(crate) fn sample(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
    fs::read(folder.join(name)).unwrap()
}

/// Pixels of one colour.
pub(crate) fn plain(width: u32, height: u32, colour: [u8; 4]) -> Pixels {
    Pixels::new(width, height, colour.repeat((width * height) as usize)).unwrap()
}

/// Waits until `found` has something, for work on other threads.
pub(crate) fn wait<T>(mut found: impl FnMut() -> Option<T>) -> T {
    let begun = Instant::now();
    loop {
        if let Some(value) = found() {
            return value;
        }
        assert!(begun.elapsed() < Duration::from_secs(20), "it never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}
