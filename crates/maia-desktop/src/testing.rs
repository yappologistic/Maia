//! Helpers for the tests of all systems.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, Instant, SystemTime};

/// An empty folder of a test's own.
pub(crate) fn folder(name: &str) -> PathBuf {
    static SWEPT: Once = Once::new();
    let all = std::env::temp_dir().join("maia-desktop-tests");
    // What earlier runs left goes when the next one begins.
    SWEPT.call_once(|| {
        for run in fs::read_dir(&all).into_iter().flatten().flatten() {
            let made = run.metadata().and_then(|about| about.modified()).ok();
            let age = made.and_then(|made| SystemTime::now().duration_since(made).ok());
            if age.is_some_and(|age| age > Duration::from_hours(1)) {
                let _ = fs::remove_dir_all(run.path());
            }
        }
    });
    let path = all.join(std::process::id().to_string()).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

/// Writes `text` to `path`, making its folders.
pub(crate) fn put(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Waits until `done`, for a few seconds at most.
pub(crate) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
