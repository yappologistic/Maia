//! Asking code of the system that can hang.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use crate::work::{self, Cancel};

/// How often one that waits looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(20);

/// Has `question` answered on a thread called `name`, unless as many as `most` says are at it
/// already: it counts them.
pub(crate) fn aside<T: Send + 'static>(
    name: &str,
    most: (&'static AtomicUsize, usize),
    patience: Duration,
    cancel: &Cancel,
    question: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    /// Counts one thread for as long as it runs.
    struct Asking(&'static AtomicUsize);
    impl Drop for Asking {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let (count, most) = most;
    let asking = count.fetch_add(1, Ordering::AcqRel);
    let one = Asking(count);
    if asking >= most {
        return None;
    }
    let (tell, told) = sync_channel(1);
    work::start(name, move || {
        let answer = question();
        // Before it is told: whoever has the answer may ask the next at once.
        drop(one);
        // Nobody may wait for it any more.
        let _ = tell.send(answer);
    })?;
    let begun = Instant::now();
    loop {
        match told.recv_timeout(LOOK) {
            Ok(answer) => return answer,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.is_cancelled() || begun.elapsed() > patience {
            return None;
        }
    }
}
