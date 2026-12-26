//! What tests of every crate need.

#![expect(
    clippy::expect_used,
    reason = "a test that has no folder to work in has to stop there"
)]

mod silent;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub use silent::SilentDisk;

/// A folder of its own for one test, which goes with everything in it when the test is over.
#[derive(Debug)]
pub struct TempFolder(PathBuf);

impl TempFolder {
    /// An empty one.
    ///
    /// # Panics
    ///
    /// When it cannot be made, since no test can go on then.
    #[expect(
        clippy::new_without_default,
        reason = "it makes a folder, which no default does"
    )]
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("maia-test-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).expect("a folder for the test");
        // What watches folders reports real paths.
        Self(path.canonicalize().expect("a real path"))
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // A test may have taken the folder away itself.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
