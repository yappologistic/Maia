//! The drives, shares, phones and cameras there are, kept up to date. They are looked at again
//! when the system says that something came or went.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::work::{self, lock};

use crate::drives::{Drive, Drives};
use crate::network::{Network, Place};
use crate::place::Kernel;
use crate::sys::devices::{News, Nudge};

/// What there is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The partitions and disks.
    pub drives: Vec<Drive>,
    /// The open shares, and the phones and cameras.
    pub places: Vec<Place>,
}

/// Looks after the [`Snapshot`] until it is dropped.
#[derive(Debug)]
pub struct Devices {
    state: Arc<State>,
    pub(crate) nudge: Option<Nudge>,
}

#[derive(Debug, Default)]
struct State {
    snapshot: Mutex<Arc<Snapshot>>,
    /// Whether there was a first look.
    is_known: AtomicBool,
    is_over: AtomicBool,
}

impl Devices {
    /// Begins to look. The first snapshot is empty; `wake` is called whenever another one is
    /// there. `session` is the address of the session bus, if there is one.
    pub fn start(
        drives: Drives,
        network: Network,
        kernel: &Kernel,
        session: Option<String>,
        wake: Wake,
    ) -> Self {
        let state = Arc::new(State::default());
        let Some((mut news, nudge)) = News::listen(kernel, session) else {
            // There is nothing to look at, and that is known.
            state.is_known.store(true, Ordering::Release);
            return Self { state, nudge: None };
        };
        let shared = Arc::clone(&state);
        work::start("devices", move || {
            while !shared.is_over.load(Ordering::Relaxed) {
                let now = Snapshot {
                    drives: drives.list(),
                    places: network.list(),
                };
                let mut snapshot = lock(&shared.snapshot);
                let is_new = **snapshot != now;
                if is_new {
                    *snapshot = Arc::new(now);
                }
                drop(snapshot);
                shared.is_known.store(true, Ordering::Release);
                if is_new {
                    wake.wake();
                }
                news.wait();
            }
        });
        Self {
            state,
            nudge: Some(nudge),
        }
    }

    /// What there was at the last look.
    pub fn now(&self) -> Arc<Snapshot> {
        Arc::clone(&lock(&self.state.snapshot))
    }

    /// Whether it has looked at least once: before that there is nothing in the snapshot.
    pub fn is_known(&self) -> bool {
        self.state.is_known.load(Ordering::Acquire)
    }

    /// Looks again soon, for a change that nobody tells of.
    pub fn look_again(&self) {
        if let Some(nudge) = &self.nudge {
            nudge.nudge();
        }
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        self.state.is_over.store(true, Ordering::Relaxed);
        if let Some(nudge) = self.nudge.take() {
            nudge.end();
        }
    }
}
