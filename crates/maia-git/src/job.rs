//! One piece of work on a thread of its own, whose result is picked up later.

use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::work::{self, Cancel, lock};

/// Work that is running or has just finished. Dropping it says that its result is no longer
/// wanted.
#[derive(Debug)]
pub struct Job<T> {
    result: Arc<Mutex<Option<T>>>,
    unwanted: Cancel,
    /// Changes are seen through even when nobody waits for them any more.
    see_through: bool,
}

/// How a [`Job`] stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome<T> {
    /// Its result, given out once.
    Done(T),
    /// It still runs.
    Working,
    /// It ended without a result, which only a system without a thread to give does, or a
    /// mistake in the work itself. Its result was also taken before.
    Lost,
}

impl<T: Send + 'static> Job<T> {
    /// Starts a question. `wake` is called when its answer can be taken.
    pub fn ask(name: &str, wake: &Wake, work: impl FnOnce(&Cancel) -> T + Send + 'static) -> Self {
        Self::start(name, wake, false, work)
    }

    /// Starts a change. It goes on when this is dropped.
    pub fn change(
        name: &str,
        wake: &Wake,
        work: impl FnOnce(&Cancel) -> T + Send + 'static,
    ) -> Self {
        Self::start(name, wake, true, work)
    }

    fn start(
        name: &str,
        wake: &Wake,
        see_through: bool,
        work: impl FnOnce(&Cancel) -> T + Send + 'static,
    ) -> Self {
        let job = Self {
            result: Arc::default(),
            unwanted: Cancel::new(),
            see_through,
        };
        let (result, unwanted, wake) = (job.result.clone(), job.unwanted.clone(), wake.clone());
        work::start(name, move || {
            let done = work(&unwanted);
            *lock(&result) = Some(done);
            // Given back first, so that a job without a result is not taken for a working one.
            drop(result);
            wake.wake();
        });
        job
    }

    /// The result, once it is there.
    pub fn take(&mut self) -> Outcome<T> {
        // Counted first: the worker leaves its result, then lets go.
        let works = Arc::strong_count(&self.result) > 1;
        match lock(&self.result).take() {
            Some(result) => Outcome::Done(result),
            None if works => Outcome::Working,
            None => Outcome::Lost,
        }
    }

    /// Stops it, a change too: git is asked to end and tidy up.
    pub fn stop(&self) {
        self.unwanted.cancel();
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        if !self.see_through {
            self.unwanted.cancel();
        }
    }
}

/// An answer that is asked for once and kept.
#[derive(Debug)]
pub(crate) enum Answer<T> {
    Asked(Job<T>),
    There(T),
}

impl<T: Default + Send + 'static> Answer<T> {
    /// Takes in what has come. True when it has just done so. An answer that was lost is an empty
    /// one.
    pub(crate) fn has_come(&mut self) -> bool {
        let Self::Asked(job) = self else { return false };
        *self = match job.take() {
            Outcome::Working => return false,
            Outcome::Done(answer) => Self::There(answer),
            Outcome::Lost => Self::There(T::default()),
        };
        true
    }

    /// The answer, once it has come.
    pub(crate) fn get(&self) -> Option<&T> {
        match self {
            Self::Asked(_) => None,
            Self::There(answer) => Some(answer),
        }
    }
}

/// Takes a finished job out of its place: its result, or `None` while it works. One that was
/// lost leaves its place too.
pub fn take<T: Send + 'static>(place: &mut Option<Job<T>>) -> Option<T> {
    match place.as_mut()?.take() {
        Outcome::Working => None,
        Outcome::Lost => {
            *place = None;
            None
        }
        Outcome::Done(result) => {
            *place = None;
            Some(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    fn wait<T: Send + 'static>(job: &mut Job<T>) -> Outcome<T> {
        loop {
            match job.take() {
                Outcome::Working => std::thread::sleep(Duration::from_millis(1)),
                other => return other,
            }
        }
    }

    #[test]
    fn a_result_is_given_out_once() {
        let mut job = Job::ask("test", &Wake::none(), |_| 7);
        assert_eq!(wait(&mut job), Outcome::Done(7));
        assert_eq!(wait(&mut job), Outcome::Lost);
    }

    type Work = Box<dyn FnOnce(&Cancel) + Send>;

    #[test]
    fn questions_end_with_whoever_asked_and_changes_do_not() {
        let (tell, told) = channel();
        let run = |job: fn(&str, &Wake, Work) -> Job<()>| {
            let (go, wait) = channel::<()>();
            let tell = tell.clone();
            let work = move |cancel: &Cancel| {
                let _ = wait.recv();
                tell.send(cancel.is_cancelled()).unwrap();
            };
            drop(job("test", &Wake::none(), Box::new(work)));
            go.send(()).unwrap();
        };
        run(|name, wake, work| Job::ask(name, wake, work));
        assert!(told.recv().unwrap());
        run(|name, wake, work| Job::change(name, wake, work));
        assert!(!told.recv().unwrap());
    }
}
