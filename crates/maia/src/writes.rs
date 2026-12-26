//! What is written that is no job: a text that is saved, a tag that files get. The window does not
//! close before it is done.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use maia_base::work::lock;

/// All that is under way.
#[derive(Clone, Default)]
pub struct Writes(Arc<All>);

#[derive(Default)]
struct All {
    list: Mutex<List>,
    /// One was written.
    written: Condvar,
}

#[derive(Default)]
struct List {
    last: u64,
    under_way: Vec<UnderWay>,
}

struct UnderWay {
    number: u64,
    /// Such as "Saving “notes.txt”".
    doing: String,
    is_written: bool,
    /// Somebody took in what came of it, or nobody will.
    is_taken: bool,
}

/// One end of something that is written. It is over when both are gone.
pub struct End {
    writes: Writes,
    number: u64,
    /// Whether this is with who writes, and not with who waits for the answer.
    is_writer: bool,
}

/// The answer to something that is written.
pub struct Written<T> {
    answer: Receiver<T>,
    _end: End,
}

impl Writes {
    /// Begins one that is known as `doing`: the end for who writes, and that for its answer.
    pub fn begin(&self, doing: String) -> (End, End) {
        let mut list = lock(&self.0.list);
        list.last += 1;
        let number = list.last;
        list.under_way.push(UnderWay {
            number,
            doing,
            is_written: false,
            is_taken: false,
        });
        let end = |is_writer| End {
            writes: self.clone(),
            number,
            is_writer,
        };
        (end(true), end(false))
    }

    /// What the first is known as.
    pub fn first(&self) -> Option<String> {
        let list = lock(&self.0.list);
        list.under_way.first().map(|it| it.doing.clone())
    }

    /// Whether nothing is being written, and all answers were taken in.
    pub fn is_empty(&self) -> bool {
        lock(&self.0.list).under_way.is_empty()
    }

    /// Whether all is written, which is waited for until `end`. Answers can still be on their way.
    pub fn wait(&self, end: Instant) -> bool {
        let rest = end.saturating_duration_since(Instant::now());
        let is_writing = |list: &mut List| list.under_way.iter().any(|it| !it.is_written);
        let waited = (self.0.written).wait_timeout_while(lock(&self.0.list), rest, is_writing);
        waited.is_ok_and(|(_, waited)| !waited.timed_out())
    }
}

impl Drop for End {
    fn drop(&mut self) {
        let mut list = lock(&self.writes.0.list);
        let mut all = list.under_way.iter_mut();
        if let Some(it) = all.find(|it| it.number == self.number) {
            it.is_written |= self.is_writer;
            it.is_taken |= !self.is_writer;
        }
        list.under_way.retain(|it| !it.is_written || !it.is_taken);
        self.writes.0.written.notify_all();
    }
}

impl<T> Written<T> {
    pub fn new(answer: Receiver<T>, end: End) -> Self {
        Self { answer, _end: end }
    }

    /// The answer, if it is there.
    pub fn try_recv(&self) -> Result<T, TryRecvError> {
        self.answer.try_recv()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn one_is_over_when_it_is_written_and_known() {
        let writes = Writes::default();
        let (writer, reader) = writes.begin("Saving a".to_owned());
        assert_eq!(writes.first().unwrap(), "Saving a");
        assert!(!writes.wait(Instant::now()));
        drop(writer);
        assert!(writes.wait(Instant::now() + Duration::from_secs(1)));
        assert!(!writes.is_empty());
        drop(reader);
        assert!(writes.is_empty());
        // Nobody wants to know what came of it: it is written all the same.
        let (writer, reader) = writes.begin("Saving b".to_owned());
        drop(reader);
        assert!(!writes.is_empty());
        drop(writer);
        assert!(writes.is_empty());
    }
}
