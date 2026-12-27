//! Folders found by a search, each with its size to follow.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use maia_base::Wake;
use maia_base::work::{Cancel, Pool, lock};
use maia_fs::stats;

/// Runs `look` with a function that tells of a folder: `news` gets what is said at once, and what
/// `size` makes of the folder's bytes once they are added up. Returns when all is said, or soon
/// after `cancel` was given.
pub(crate) fn sized<N: Send + 'static>(
    news: Sender<N>,
    wake: &Wake,
    cancel: &Cancel,
    size: fn(PathBuf, u64) -> N,
    look: impl FnOnce(&(dyn Fn(PathBuf, N) + Sync)),
) {
    // Two at a time: one huge folder does not hold up the sizes of the small ones.
    let sizes = Pool::new("folder sizes", 2);
    let news = Mutex::new(news);
    look(&|path, found| {
        let news = lock(&news).clone();
        // The other side only goes when it cancels.
        let _ = news.send(found);
        wake.wake();
        let (cancel, wake) = (cancel.clone(), wake.clone());
        sizes.run(move || {
            if cancel.is_cancelled() {
                return;
            }
            let (total, _) = stats::count(&path, 2, &cancel);
            if !cancel.is_cancelled() {
                let _ = news.send(size(path, total.size));
                // Before the last wake, so that the end is seen on it.
                drop(news);
                wake.wake();
            }
        });
    });
    drop(news);
    // The pool drops what waits when it goes, so it stays until the last size is begun.
    let (begun, all_begun) = channel::<()>();
    sizes.run(move || drop(begun));
    let _ = all_begun.recv();
    wake.wake();
}
