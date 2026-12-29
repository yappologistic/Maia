//! Disks for tests: those that the computer has.

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::sync::OnceLock;

#[cfg(target_os = "macos")]
use maia_base::tool::Tools;
use maia_testkit::{MOUNTING, found};

/// A folder on another disk than the one for temporary files, called `name`. The computers that
/// only run tests have a folder for them that may be on one; no other disk is anybody's to try.
pub(super) fn elsewhere(name: &str) -> Option<PathBuf> {
    let far = second_disk(Path::new(&std::env::var_os("RUNNER_TEMP")?)).join(name);
    fs::create_dir(&far).is_ok().then_some(far)
}

#[cfg(windows)]
fn second_disk(temporary: &Path) -> PathBuf {
    temporary.to_owned()
}

/// One in a file, which is there until the computer is thrown away.
#[cfg(target_os = "macos")]
fn second_disk(temporary: &Path) -> PathBuf {
    static MADE: OnceLock<PathBuf> = OnceLock::new();
    let made = MADE.get_or_init(|| {
        let image = temporary.join(format!("maia-far-{}.dmg", std::process::id()));
        let at = image.with_extension("");
        fs::create_dir(&at).unwrap();
        let hdiutil = |words: &[&str], paths: &[&Path]| {
            let tool = Tools::system().tool("hdiutil").unwrap();
            let answer = tool.args(words).args(paths).run().unwrap();
            assert!(answer.ok(), "{}", answer.complaint);
        };
        hdiutil(
            &["create", "-size", "300m", "-fs", "APFS", "-volname", "far"],
            &[&image],
        );
        hdiutil(&["attach", "-nobrowse", "-mountpoint"], &[&at, &image]);
        at
    });
    made.clone()
}

/// Nothing can be mounted here.
pub(crate) enum Disk {}

impl Disk {
    pub(crate) fn small(_at: &Path, _size: u32) -> Option<Self> {
        found(MOUNTING, None)
    }

    pub(super) fn caseless(_at: &Path) -> Option<Self> {
        found(MOUNTING, None)
    }

    /// Theirs all have one that goes in steps.
    pub(super) fn slow_clock(_at: &Path) -> Option<Self> {
        found(MOUNTING, None)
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
