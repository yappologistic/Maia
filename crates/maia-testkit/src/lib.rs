//! What tests of every crate need.

#![expect(
    clippy::expect_used,
    clippy::missing_panics_doc,
    reason = "a test that cannot have what it needs has to stop there"
)]

mod cases;
mod damage;
mod needs;
mod sys;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub use cases::{Dice, cases};
pub use needs::{
    ADMINISTRATOR, JUNCTIONS, MARKS, MOUNTING, NO_TEXT, PIPES, SIGNALS, TAGS, found, has, needs,
    needs_one,
};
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
            let made = std::fs::create_dir(&path);
            // A run that was ended left its own, and this one got its number.
            let is_taken = |why: &std::io::Error| why.kind() == ErrorKind::AlreadyExists;
            if !made.as_ref().is_err_and(is_taken) {
                made.expect("a folder for the test");
                break path;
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

/// Makes `files` in `folder`, each with its name in it; those that end in a slash are folders. What
/// has a name with a dot in front is hidden, as programs of every system have it.
pub fn fill(folder: &Path, files: &[&str]) {
    for file in files {
        let mut at = folder.to_path_buf();
        for name in file.split_inclusive('/') {
            at.push(name.trim_end_matches('/'));
            if at.exists() {
                continue;
            }
            if name.ends_with('/') {
                std::fs::create_dir(&at).expect("a folder in it");
            } else {
                std::fs::write(&at, file).expect("a file in it");
            }
            if name.starts_with('.') {
                hide(&at);
            }
        }
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // A test may have taken the folder away itself.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
