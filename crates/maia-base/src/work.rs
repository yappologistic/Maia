//! Work away from the frame: named threads, a small pool, and a way to say "never mind".

use std::collections::VecDeque;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Enough for every worker here; recursion over folders keeps its own list instead of the stack.
const STACK: usize = 1 << 20;

/// Starts a named thread. `None` when the system has none to give; the work is dropped then,
/// and whoever waits for it sees its channel close.
pub fn start(name: &str, work: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    thread::Builder::new()
        .name(name.to_owned())
        .stack_size(STACK)
        .spawn(work)
        .ok()
}

/// Has the calling thread do its work when nothing else is to be done, for as long as it runs.
pub fn come_last() {
    crate::sys::process::come_last();
}

/// A lock whose holder may have panicked. What it guards is always left whole here, so a panic
/// elsewhere is no reason for another.
pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many threads to share work among: the processors there are, `most` at the highest.
pub fn threads(most: usize) -> usize {
    thread::available_parallelism()
        .map_or(2, usize::from)
        .clamp(1, most)
}

/// Has `most` threads at most do `work`, this one among them, and gives back what each returned.
/// They have to share what there is to do: where the system has no more threads to give, those there
/// are do all of it. What one that panicked had done is lost, no more.
pub fn together<R: Send>(most: usize, work: impl Fn() -> R + Sync) -> Vec<R> {
    thread::scope(|scope| {
        let others: Vec<_> = (1..most)
            .map_while(|_| thread::Builder::new().spawn_scoped(scope, &work).ok())
            .collect();
        let mut done = vec![work()];
        done.extend(others.into_iter().filter_map(|other| other.join().ok()));
        done
    })
}

/// Does both, at once where the system has a thread to give.
pub fn both(one: impl FnOnce() + Send, other: impl FnOnce()) {
    let one = Mutex::new(Some(one));
    let first = || {
        let one = lock(&one).take();
        if let Some(one) = one {
            one();
        }
    };
    thread::scope(|scope| {
        let has_thread = thread::Builder::new().spawn_scoped(scope, first).is_ok();
        other();
        if !has_thread {
            first();
        }
    });
}

/// Has several threads work on the numbers below `end`, a stretch each, and gives their results in
/// order. Fewer than `least` numbers for each are not worth a thread. The calling thread is one of
/// them, so it is not for the one that draws.
pub fn split<R: Send>(end: u32, least: u32, work: impl Fn(Range<u32>) -> R + Sync) -> Vec<R> {
    let parts = (end / least.max(1)).clamp(1, threads(8) as u32);
    let part = |n: u32| {
        let at = |n: u32| (u64::from(end) * u64::from(n) / u64::from(parts)) as u32;
        at(n)..at(n + 1)
    };
    let next = AtomicU32::new(0);
    let each = || {
        let take = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|n| *n < parts);
        let parts = std::iter::from_fn(take);
        parts.map(|n| (n, work(part(n)))).collect::<Vec<_>>()
    };
    let mut done: Vec<_> = together(parts as usize, each)
        .into_iter()
        .flatten()
        .collect();
    done.sort_unstable_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, done)| done).collect()
}

/// Tells work that its result is no longer wanted. Clones are the same signal.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// A signal not yet given.
    pub fn new() -> Self {
        Self::default()
    }

    /// Never mind.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether to stop. Cheap enough for the inside of a loop.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Cancels when dropped, for work that lives as long as the thing that wants it.
#[derive(Debug, Default)]
pub struct CancelOnDrop(pub Cancel);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

type Job = Box<dyn FnOnce() + Send>;

struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
    /// How long a thread waits for more work before it ends.
    rest: Duration,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    threads: usize,
    idle: usize,
    closed: bool,
}

/// A few threads that share a queue. They start when there is work, end after resting for a
/// while, and the pool's drop drops what has not begun.
pub struct Pool {
    name: &'static str,
    most: usize,
    shared: Arc<Shared>,
}

impl Pool {
    /// A pool of at most `most` threads. None of them runs yet.
    pub fn new(name: &'static str, most: usize) -> Self {
        Self::resting(name, most, Duration::from_secs(5))
    }

    fn resting(name: &'static str, most: usize, rest: Duration) -> Self {
        let shared = Shared {
            queue: Mutex::default(),
            ready: Condvar::new(),
            rest,
        };
        Self {
            name,
            most: most.max(1),
            shared: Arc::new(shared),
        }
    }

    /// Queues `job` behind the others.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        self.add(Box::new(job), false);
    }

    /// Queues `job` ahead of the others: what the person looks at now.
    pub fn run_first(&self, job: impl FnOnce() + Send + 'static) {
        self.add(Box::new(job), true);
    }

    /// Drops every job that has not begun.
    pub fn clear(&self) {
        let dropped = std::mem::take(&mut lock(&self.shared.queue).jobs);
        // Outside the lock: what a job holds may do anything when it goes.
        drop(dropped);
    }

    /// Jobs that have not begun.
    pub fn waiting(&self) -> usize {
        lock(&self.shared.queue).jobs.len()
    }

    fn add(&self, job: Job, first: bool) {
        let mut queue = lock(&self.shared.queue);
        if first {
            queue.jobs.push_front(job);
        } else {
            queue.jobs.push_back(job);
        }
        if queue.idle >= queue.jobs.len() {
            drop(queue);
            self.shared.ready.notify_one();
        } else if queue.threads < self.most {
            queue.threads += 1;
            drop(queue);
            let shared = Arc::clone(&self.shared);
            if start(self.name, move || serve(&shared)).is_none() {
                lock(&self.shared.queue).threads -= 1;
            }
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let mut queue = lock(&self.shared.queue);
        queue.closed = true;
        let dropped = std::mem::take(&mut queue.jobs);
        drop(queue);
        drop(dropped);
        self.shared.ready.notify_all();
    }
}

impl std::fmt::Debug for Pool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pool")
            .field("name", &self.name)
            .field("most", &self.most)
            .finish_non_exhaustive()
    }
}

fn serve(shared: &Shared) {
    while let Some(job) = next(shared) {
        // One that panics is lost. The others still have their thread.
        let _ = catch_unwind(AssertUnwindSafe(job));
    }
}

/// The next job, or none when the thread has rested long enough. It no longer counts then: whoever
/// adds a job after this starts a new one.
fn next(shared: &Shared) -> Option<Job> {
    let mut queue = lock(&shared.queue);
    let mut has_rested = false;
    while !queue.closed {
        if let Some(job) = queue.jobs.pop_front() {
            return Some(job);
        }
        if has_rested {
            break;
        }
        queue.idle += 1;
        let (back, rested) = shared
            .ready
            .wait_timeout(queue, shared.rest)
            .unwrap_or_else(PoisonError::into_inner);
        queue = back;
        queue.idle -= 1;
        has_rested = rested.timed_out();
    }
    queue.threads -= 1;
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    #[test]
    fn several_do_all_there_is_to_do_once() {
        let next = AtomicUsize::new(0);
        let work = || {
            let take = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|n| *n < 1000);
            std::iter::from_fn(take).collect::<Vec<_>>()
        };
        let done = together(4, work);
        assert_eq!(done.len(), 4);
        let mut all: Vec<_> = done.into_iter().flatten().collect();
        all.sort_unstable();
        assert_eq!(all, (0..1000).collect::<Vec<_>>());
        assert_eq!(together(0, || 5), [5], "whoever asks is always one of them");
        let (mut one, mut other) = (0, 0);
        both(|| one += 1, || other += 1);
        assert_eq!((one, other), (1, 1));
        let parts = split(100, 7, |range| range);
        let all: Vec<u32> = parts.into_iter().flatten().collect();
        assert_eq!(all, (0..100).collect::<Vec<_>>(), "in order");
    }

    #[test]
    fn a_pool_does_everything_with_no_more_threads_than_it_may() {
        let pool = Pool::new("test", 3);
        let (tx, rx) = mpsc::channel();
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        for n in 0..200 {
            let (tx, now, most) = (tx.clone(), Arc::clone(&now), Arc::clone(&most));
            pool.run(move || {
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                thread::sleep(Duration::from_micros(50));
                now.fetch_sub(1, Ordering::SeqCst);
                tx.send(n).unwrap();
            });
        }
        drop(tx);
        let mut got: Vec<i32> = rx.iter().collect();
        got.sort_unstable();
        assert_eq!(got, (0..200).collect::<Vec<_>>());
        assert!(most.load(Ordering::SeqCst) <= 3);
    }

    #[test]
    fn what_is_wanted_now_goes_first_and_the_rest_can_be_dropped() {
        let pool = Pool::new("test", 1);
        let (go, gate) = mpsc::channel::<()>();
        let (begun, has_begun) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        pool.run(move || {
            begun.send(()).unwrap();
            gate.recv().unwrap();
        });
        has_begun.recv().unwrap();
        let send = |n: i32| {
            let tx = tx.clone();
            move || tx.send(n).unwrap()
        };
        pool.run(send(1));
        pool.clear();
        pool.run(send(2));
        pool.run_first(send(3));
        assert_eq!(pool.waiting(), 2);
        go.send(()).unwrap();
        assert_eq!((rx.recv().unwrap(), rx.recv().unwrap()), (3, 2));
    }

    #[test]
    fn a_job_that_comes_as_the_thread_goes_is_done() {
        let pool = Pool::resting("test", 1, Duration::from_micros(20));
        let (tx, rx) = mpsc::channel();
        for n in 0..30_000 {
            let tx = tx.clone();
            pool.run(move || tx.send(n).unwrap());
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(n));
            let begun = std::time::Instant::now();
            while begun.elapsed() < Duration::from_micros(60 + n % 40) {
                std::hint::spin_loop();
            }
        }
    }

    #[test]
    fn a_job_that_panics_leaves_the_others_their_thread() {
        let pool = Pool::new("test", 1);
        let (go, gate) = mpsc::channel::<()>();
        let (tx, rx) = mpsc::channel();
        pool.run(move || {
            let _ = gate.recv();
            panic!("on purpose");
        });
        pool.run(move || tx.send(1).unwrap());
        drop(go);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(1));
    }

    #[test]
    fn a_dropped_pool_drops_what_waits() {
        let pool = Pool::new("test", 1);
        let (go, gate) = mpsc::channel::<()>();
        let (tx, rx) = mpsc::channel::<()>();
        pool.run(move || {
            let _ = gate.recv();
        });
        for _ in 0..5 {
            let tx = tx.clone();
            pool.run(move || drop(tx));
        }
        drop(tx);
        drop(pool);
        assert!(rx.recv().is_err(), "the jobs were dropped, not run");
        drop(go);
    }
}
