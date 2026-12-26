//! How much memory pictures may take while they are being read, all threads together.
//!
//! A picture at full size is far larger than what is kept of it. Several workers on large ones
//! at once would briefly take many hundreds of megabytes, so the later ones wait their turn.

use std::sync::{Condvar, Mutex, PoisonError};

use maia_base::work::lock;

/// Enough for a few photos at a time. One picture may always be read, however large it is.
const MOST: u64 = 160 << 20;

static TAKEN: Mutex<u64> = Mutex::new(0);
static GIVEN_BACK: Condvar = Condvar::new();

/// A part of the memory, given back when dropped.
pub(super) struct Share(u64);

/// Waits until `bytes` are free. Never called while holding a share: two that wait for each
/// other would wait for good.
pub(super) fn take(bytes: u64) -> Share {
    let mut taken = lock(&TAKEN);
    while *taken > 0 && *taken + bytes > MOST {
        taken = GIVEN_BACK
            .wait(taken)
            .unwrap_or_else(PoisonError::into_inner);
    }
    *taken += bytes;
    Share(bytes)
}

impl Drop for Share {
    fn drop(&mut self) {
        *lock(&TAKEN) -= self.0;
        GIVEN_BACK.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_large_picture_waits_for_the_one_before() {
        let first = take(MOST);
        let (tx, rx) = mpsc::channel();
        maia_base::work::start("test", move || {
            let _second = take(MOST * 2);
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        drop(first);
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
