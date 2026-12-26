//! Sharing a list of work among threads.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use maia_base::work::{Cancel, threads};

/// Calls `each` for every number below `count`, on `most` threads at most, and gives back what
/// it returned in order: `None` for the numbers left when `cancel` was given. Each thread has a
/// value of its own to work with.
pub(crate) fn map<L: Default, T: Send>(
    count: usize,
    most: usize,
    cancel: &Cancel,
    each: impl Fn(&mut L, usize) -> T + Sync,
) -> Vec<Option<T>> {
    let next = AtomicUsize::new(0);
    let work = || {
        let (mut own, mut done) = (L::default(), Vec::new());
        while !cancel.is_cancelled() {
            let at = next.fetch_add(1, Relaxed);
            if at >= count {
                break;
            }
            done.push((at, each(&mut own, at)));
        }
        done
    };
    let mut out: Vec<Option<T>> = Vec::new();
    out.resize_with(count, || None);
    let mut place = |done: Vec<(usize, T)>| {
        for (at, value) in done {
            if let Some(slot) = out.get_mut(at) {
                *slot = Some(value);
            }
        }
    };
    std::thread::scope(|scope| {
        let others: Vec<_> = (1..threads(most.max(1)).min(count))
            .map(|_| scope.spawn(work))
            .collect();
        place(work());
        // What a thread that panicked had done is lost, no more.
        others
            .into_iter()
            .filter_map(|other| other.join().ok())
            .for_each(&mut place);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_done_once_and_in_its_place() {
        let squares = map(1000, 8, &Cancel::new(), |(): &mut (), n| n * n);
        assert!(
            squares
                .iter()
                .enumerate()
                .all(|(n, got)| *got == Some(n * n))
        );
        let cancel = Cancel::new();
        let some = map(1000, 4, &cancel, |(): &mut (), n| {
            if n == 10 {
                cancel.cancel();
            }
            n
        });
        assert_eq!(some[10], Some(10));
        assert_eq!(some[999], None);
    }
}
