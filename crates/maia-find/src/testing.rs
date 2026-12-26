//! What the tests share: a folder of their own that goes when they end.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_testkit::TempFolder;

pub(crate) struct Tree(TempFolder);

impl Tree {
    pub(crate) fn new() -> Self {
        Self(TempFolder::new())
    }

    pub(crate) fn root(&self) -> &Path {
        self.0.path()
    }

    pub(crate) fn path(&self, path: &str) -> PathBuf {
        self.root().join(path).components().collect()
    }

    pub(crate) fn folder(&self, path: &str) -> PathBuf {
        let path = self.path(path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    pub(crate) fn file(&self, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    /// A link that leads to `target`. False where this person cannot make any.
    pub(crate) fn link(&self, target: impl AsRef<Path>, path: &str) -> bool {
        maia_testkit::link(target, &self.path(path))
    }

    /// Sets when a file was last written, in seconds since 1970.
    pub(crate) fn written(&self, path: &str, seconds: i64) {
        let file = fs::File::options()
            .write(true)
            .open(self.path(path))
            .unwrap();
        file.set_modified(maia_base::time::from_seconds(seconds))
            .unwrap();
    }
}

/// A path with `/` between its names, as the tests write them.
pub(crate) fn slashed(path: impl AsRef<Path>) -> String {
    let path = path.as_ref().to_str().unwrap();
    path.replace(std::path::MAIN_SEPARATOR, "/")
}

/// The top of a disk: `/`, or a drive.
pub(crate) fn top() -> String {
    maia_base::paths::top(&std::env::temp_dir())
        .to_str()
        .unwrap()
        .into()
}

/// Looks until `ready` gives something. Ten seconds are plenty for anything here.
pub(crate) fn until<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "it never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}
