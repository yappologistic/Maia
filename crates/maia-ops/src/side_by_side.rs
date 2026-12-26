//! Things that programs change or make one at a time, several of them at once.

use std::io;
use std::path::Path;
use std::sync::Mutex;

use maia_base::work::{lock, threads};

use crate::crew::share;
use crate::job::Work;

/// The most programs at work for one job. Each may take hundreds of megabytes for a big picture.
const MOST: usize = 8;

/// How many programs that keep one processor busy to run for `count` things.
pub(crate) fn at_once(count: usize) -> usize {
    threads(MOST).min(count).max(1)
}

/// Does `one` for each of `things`, `at_once` of them at a time, and gives back in their order
/// what came of those that went well. What went wrong with the others is noted.
pub(crate) fn each<T: Sync, R: Send>(
    work: &Work<'_>,
    things: &[T],
    at_once: usize,
    path: impl Fn(&T) -> &Path + Sync,
    one: impl Fn(&T) -> io::Result<R> + Sync,
) -> Vec<R> {
    let done = Mutex::new(Vec::new());
    // The last one is taken first.
    let turns = things.iter().enumerate().rev().collect();
    share(at_once, turns, |(turn, thing), _| {
        if work.state.stop() {
            return;
        }
        let path = path(thing);
        work.state.current_path(path);
        match one(thing) {
            Ok(result) => lock(&done).push((turn, result)),
            Err(error) => work.state.problem(path, &error),
        }
        work.state.item_done();
    });
    let mut done = lock(&done);
    done.sort_unstable_by_key(|(turn, _)| *turn);
    done.drain(..).map(|(_, result)| result).collect()
}
