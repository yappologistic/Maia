//! Many small errands shared among a few threads, where each errand may lead to more.
//!
//! A folder's files are independent of each other, and most of the time spent on a small one is
//! the kernel's; several at once keep it busy. The thread that asks does its part of the work, and
//! others are started only once errands pile up, so a single file costs no thread.

use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::{Builder, Scope};

use maia_base::work::lock;

/// Room for a worker's few frames; nothing here recurses.
const STACK: usize = 512 << 10;

struct List<E> {
    /// The newest is taken first: what a folder holds is done before the next folder is opened,
    /// so few folders are open at a time.
    waiting: Vec<E>,
    /// Errands taken and not yet done, which may still add some.
    busy: usize,
    threads: usize,
    idle: usize,
}

struct Shared<E> {
    list: Mutex<List<E>>,
    ready: Condvar,
    most: usize,
}

/// Where an errand leaves what it leads to.
pub(crate) struct More<'a, E>(&'a dyn Fn(Vec<E>));

impl<E> More<'_, E> {
    /// Adds errands. The last one is taken first.
    pub(crate) fn add(&self, errands: Vec<E>) {
        (self.0)(errands);
    }
}

/// Does `first` and everything it leads to on at most `most` threads, this one among them.
/// Returns once all of it is done.
pub(crate) fn share<E: Send>(most: usize, first: Vec<E>, work: impl Fn(E, &More<'_, E>) + Sync) {
    let shared = Shared {
        list: Mutex::new(List {
            waiting: Vec::new(),
            busy: 0,
            threads: 1,
            idle: 0,
        }),
        ready: Condvar::new(),
        most,
    };
    std::thread::scope(|scope| {
        add(scope, &shared, &work, first);
        serve(scope, &shared, &work);
    });
}

fn add<'scope, E: Send, W: Fn(E, &More<'_, E>) + Sync>(
    scope: &'scope Scope<'scope, '_>,
    shared: &'scope Shared<E>,
    work: &'scope W,
    errands: Vec<E>,
) {
    let mut list = lock(&shared.list);
    list.waiting.extend(errands);
    // The one who adds takes the next errand itself; the rest is for others.
    let spare = list.waiting.len().saturating_sub(1);
    let wanted = spare.saturating_sub(list.idle);
    let room = shared.most.saturating_sub(list.threads);
    let new = wanted.min(room);
    list.threads += new;
    let wake = list.idle.min(spare);
    drop(list);
    if wake > 0 {
        shared.ready.notify_all();
    }
    for _ in 0..new {
        let started = Builder::new()
            .name("copy".to_owned())
            .stack_size(STACK)
            .spawn_scoped(scope, move || serve(scope, shared, work));
        if started.is_err() {
            // The system has no thread to give: those there are do the work.
            lock(&shared.list).threads -= 1;
        }
    }
}

/// Counts an errand as done even when it panics, so that the others end.
struct Taken<'a, E>(&'a Shared<E>);

impl<E> Drop for Taken<'_, E> {
    fn drop(&mut self) {
        let mut list = lock(&self.0.list);
        list.busy -= 1;
        if list.busy == 0 && list.waiting.is_empty() {
            drop(list);
            self.0.ready.notify_all();
        }
    }
}

fn serve<'scope, E: Send, W: Fn(E, &More<'_, E>) + Sync>(
    scope: &'scope Scope<'scope, '_>,
    shared: &'scope Shared<E>,
    work: &'scope W,
) {
    loop {
        let mut list = lock(&shared.list);
        let errand = loop {
            if let Some(errand) = list.waiting.pop() {
                break errand;
            }
            if list.busy == 0 {
                return;
            }
            list.idle += 1;
            list = shared
                .ready
                .wait(list)
                .unwrap_or_else(PoisonError::into_inner);
            list.idle -= 1;
        };
        list.busy += 1;
        drop(list);
        let _taken = Taken(shared);
        let more = |errands| add(scope, shared, work, errands);
        work(errand, &More(&more));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn every_errand_is_done_once_with_those_it_leads_to() {
        fn count(n: u64) -> u64 {
            1 + (1..=n / 2).map(count).sum::<u64>()
        }
        let sum = AtomicU64::new(0);
        // Each number leads to all below it that are half of it or less.
        share(4, vec![64_u64], |n, more| {
            sum.fetch_add(1, Ordering::Relaxed);
            more.add((1..=n / 2).collect());
        });
        assert_eq!(sum.load(Ordering::Relaxed), count(64));
    }

    #[test]
    fn one_errand_needs_no_other_thread_and_many_get_some() {
        let who = Mutex::new(HashSet::new());
        let me = std::thread::current().id();
        let note = |_: u8, _: &More<'_, u8>| {
            lock(&who).insert(std::thread::current().id());
            std::thread::sleep(Duration::from_millis(5));
        };
        share(4, vec![1], note);
        assert_eq!(*lock(&who), HashSet::from([me]));
        share(3, vec![0; 30], note);
        assert_eq!(lock(&who).len(), 3, "no more than asked for");
    }
}
