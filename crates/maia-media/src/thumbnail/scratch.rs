//! Names for the files that other programs write their pictures to.

use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use maia_base::files;

/// A folder of ours, for the person alone. It is not in the common one for temporary files:
/// there someone else could be waiting for a name to appear.
#[derive(Clone, Debug)]
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// A name that nothing has yet. What is there when it is dropped goes with it.
    pub(crate) fn file(&self, extension: &str) -> Option<ScratchFile> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        files::private_folder(&self.0).ok()?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{}-{number}.{extension}", std::process::id());
        let path = self.0.join(name);
        // Left by a run that was killed, under a number that came round again.
        remove(&path);
        Some(ScratchFile(path))
    }
}

/// A file that is removed when this is dropped.
#[derive(Debug)]
pub(crate) struct ScratchFile(PathBuf);

impl Deref for ScratchFile {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchFile {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// Removes what a program left there, which is a folder where one was made for it.
fn remove(path: &Path) {
    let _ = fs::remove_file(path).or_else(|_| fs::remove_dir_all(path));
}
