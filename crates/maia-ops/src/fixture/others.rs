//! Disks for tests: those that the computer has.

use std::fs;
use std::path::{Path, PathBuf};

/// A folder on another disk than the one for temporary files, called `name`. The computers that
/// only run tests have a folder for them that may be on one; no other disk is anybody's to try.
pub(super) fn elsewhere(name: &str) -> Option<PathBuf> {
    let far = Path::new(&std::env::var_os("RUNNER_TEMP")?).join(name);
    fs::create_dir(&far).is_ok().then_some(far)
}

/// Nothing can be mounted here.
pub(crate) enum Disk {}

impl Disk {
    pub(crate) fn small(_at: &Path, _size: u32) -> Option<Self> {
        None
    }

    pub(super) fn caseless(_at: &Path) -> Option<Self> {
        None
    }

    pub(crate) fn free(&self) -> u64 {
        match *self {}
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        match *self {}
    }
}
