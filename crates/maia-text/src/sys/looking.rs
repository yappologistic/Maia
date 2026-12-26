//! Waiting for a file to change by looking at it now and then. No more is needed: it is one file,
//! and only as long as somebody reads it.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use maia_base::work::lock;

use super::Event;

/// How often it is looked at.
const LOOK: Duration = Duration::from_millis(400);

/// Ends the waiting from another thread. Clones are the same signal.
#[derive(Clone)]
pub(crate) struct Stop(Arc<(Mutex<bool>, Condvar)>);

impl Stop {
    #[expect(clippy::unnecessary_wraps, reason = "on other systems it can fail")]
    pub(crate) fn new() -> Option<Self> {
        Some(Self(Arc::default()))
    }

    pub(crate) fn stop(&self) {
        let (is_over, bell) = &*self.0;
        *lock(is_over) = true;
        bell.notify_all();
    }

    /// Waits; `true` when it was told to stop meanwhile.
    pub(crate) fn wait(&self, time: Duration) -> bool {
        let (is_over, bell) = &*self.0;
        let waited = bell.wait_timeout_while(lock(is_over), time, |is_over| !*is_over);
        *waited.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Has a path looked at. Whoever looks finds out what was done to the file.
pub(crate) struct Watch(Stop);

impl Watch {
    pub(crate) fn new(_: &Path, stop: Stop) -> Self {
        Self(stop)
    }

    pub(crate) fn stop(&self) -> &Stop {
        &self.0
    }

    /// The path is all there is to know, and it stays.
    #[expect(
        clippy::needless_pass_by_ref_mut,
        clippy::unused_self,
        reason = "other systems need it"
    )]
    pub(crate) fn renew(&mut self) {}

    /// Waits until it is time to look again.
    #[expect(clippy::needless_pass_by_ref_mut, reason = "other systems need it")]
    pub(crate) fn wait(&mut self) -> Event {
        if self.0.wait(LOOK) {
            Event::Stopped
        } else {
            Event::Changed
        }
    }
}
