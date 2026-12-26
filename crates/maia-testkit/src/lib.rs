//! What tests of every crate need.

#![expect(
    clippy::expect_used,
    clippy::missing_panics_doc,
    reason = "a test that cannot have what it needs has to stop there"
)]

mod sys;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub use sys::*;

/// A folder of its own for one test, which goes with everything in it when the test is over.
#[derive(Debug)]
pub struct TempFolder(PathBuf);

impl TempFolder {
    /// An empty one.
    #[expect(
        clippy::new_without_default,
        reason = "it makes a folder, which no default does"
    )]
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("maia-test-{}-{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                // Left by a run that was ended, whose number this one got.
                Err(why) if why.kind() == ErrorKind::AlreadyExists => {}
                Err(why) => panic!("a folder for the test: {why}"),
            }
        };
        // What watches folders reports real paths.
        Self(real_path(&path))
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
