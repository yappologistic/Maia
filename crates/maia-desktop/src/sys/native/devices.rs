//! Drives that come and go. Nobody tells of them without a window to tell, so they are counted
//! every now and then, which asks no disk.

use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

use maia_base::own::desktop::letters;

use crate::place::Kernel;

const BETWEEN: Duration = Duration::from_secs(2);

/// Has the next look begin at once.
#[derive(Debug)]
pub(crate) struct Nudge(SyncSender<()>);

impl Nudge {
    pub(crate) fn nudge(&self) {
        // One that waits already is enough.
        let _ = self.0.try_send(());
    }

    /// There will be no other. Whoever waits is told, for the way here is closed with this.
    pub(crate) fn end(self) {
        drop(self);
    }
}

/// Tells when it is worth looking again.
pub(crate) struct News {
    nudged: Receiver<()>,
    seen: u64,
}

impl News {
    /// `None` for a stand-in of the kernel, where nothing comes or goes.
    pub(crate) fn listen(kernel: &Kernel, _: Option<String>) -> Option<(Self, Nudge)> {
        if *kernel != Kernel::system() {
            return None;
        }
        let (nudge, nudged) = sync_channel(1);
        let seen = letters();
        Some((Self { nudged, seen }, Nudge(nudge)))
    }

    /// Waits until something came or went, or somebody wants to know.
    pub(crate) fn wait(&mut self) {
        while self.nudged.recv_timeout(BETWEEN) == Err(RecvTimeoutError::Timeout) {
            let now = letters();
            if std::mem::replace(&mut self.seen, now) != now {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nudge_and_the_end_are_heard() {
        let (mut news, nudge) = News::listen(&Kernel::system(), None).unwrap();
        nudge.nudge();
        nudge.nudge();
        news.wait();
        nudge.end();
        news.wait();
        let stand_in = Kernel::stand_in(std::path::Path::new("x"));
        assert!(News::listen(&stand_in, None).is_none());
    }
}
