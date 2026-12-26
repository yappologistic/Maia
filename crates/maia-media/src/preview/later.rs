//! One answer that takes a while.

use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use maia_base::Wake;
use maia_base::work::{self, Cancel, CancelOnDrop};

/// What there is of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    /// It is being worked on.
    Waiting,
    /// Here it is.
    Ready(T),
    /// There will be none: the system had no thread to give.
    Lost,
}

/// Something found out on a thread of its own. Dropping it tells that to give up.
#[derive(Debug)]
pub struct Later<T> {
    receiver: Receiver<T>,
    answer: Answer<T>,
    _cancel: CancelOnDrop,
}

impl<T: Send + 'static> Later<T> {
    /// Begins `find`, and calls `wake` when it is done.
    pub fn new(wake: Wake, find: impl FnOnce(&Cancel) -> T + Send + 'static) -> Self {
        let (sender, receiver) = sync_channel(1);
        let cancel = Cancel::new();
        let asked = cancel.clone();
        work::start("preview", move || {
            // Nobody may be there to take it any more.
            let _ = sender.send(find(&asked));
            wake.wake();
        });
        Self {
            receiver,
            answer: Answer::Waiting,
            _cancel: CancelOnDrop(cancel),
        }
    }

    /// The answer as far as it is known. Never blocks.
    pub fn get(&mut self) -> &mut Answer<T> {
        if matches!(self.answer, Answer::Waiting) {
            match self.receiver.try_recv() {
                Ok(found) => self.answer = Answer::Ready(found),
                Err(TryRecvError::Disconnected) => self.answer = Answer::Lost,
                Err(TryRecvError::Empty) => {}
            }
        }
        &mut self.answer
    }
}
