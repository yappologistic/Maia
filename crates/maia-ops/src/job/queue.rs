//! Jobs that move data take turns on each disk. Two copies onto one drive at once take longer
//! than one after the other, and each shows a time left that is wrong. Jobs on other disks, and
//! quick ones such as renames, never wait.

use std::sync::{Condvar, Mutex, PoisonError};

use maia_base::work::lock;

use super::disks::Disk;
use super::state::State;

/// The jobs that hold a disk or wait for one. A job leaves it when it ends, so there are never
/// more than there are jobs.
#[derive(Debug, Default)]
pub(crate) struct Queue {
    lanes: Mutex<Vec<Lane>>,
    turn: Condvar,
}

#[derive(Debug)]
struct Lane {
    id: u64,
    /// Its place in the line; the lowest goes first. Its number until it is moved.
    rank: u64,
    label: String,
    disks: Vec<Disk>,
    running: bool,
}

/// A place in the line, given up when dropped.
#[derive(Debug)]
pub(crate) struct Turn<'a> {
    queue: &'a Queue,
    id: u64,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(&self.queue.lanes).retain(|lane| lane.id != self.id);
        self.queue.turn.notify_all();
    }
}

impl Queue {
    /// Has the waiting look again: one was told to start, or cancelled.
    pub(crate) fn poke(&self) {
        // Taken so that one between its look and its wait does not miss this.
        drop(lock(&self.lanes));
        self.turn.notify_all();
    }

    pub(crate) fn running(&self) -> Vec<u64> {
        let lanes = lock(&self.lanes);
        let running = lanes.iter().filter(|lane| lane.running);
        running.map(|lane| lane.id).collect()
    }

    /// Those that wait, the next one first.
    pub(crate) fn waiting(&self) -> Vec<u64> {
        let line = waiting(&lock(&self.lanes));
        line.into_iter().map(|(_, id)| id).collect()
    }

    /// Puts the waiting job `id` before the waiting job `before`, or last. The ranks the waiting
    /// have among them are handed out in the new order, so no running job is overtaken.
    pub(crate) fn move_to(&self, id: u64, before: Option<u64>) {
        let mut lanes = lock(&self.lanes);
        let line = waiting(&lanes);
        let (ranks, mut ids): (Vec<_>, Vec<_>) = line.into_iter().unzip();
        let Some(from) = ids.iter().position(|&other| other == id) else {
            return;
        };
        ids.remove(from);
        let to = before.and_then(|before| ids.iter().position(|&other| other == before));
        ids.insert(to.unwrap_or(ids.len()), id);
        for (id, rank) in ids.into_iter().zip(ranks) {
            if let Some(lane) = lanes.iter_mut().find(|lane| lane.id == id) {
                lane.rank = rank;
            }
        }
        drop(lanes);
        self.turn.notify_all();
    }

    /// Waits until no job that runs, and none ahead in the line, uses one of `disks`, or until
    /// the job is told to start anyway. `None` when it was cancelled first.
    pub(crate) fn take_turn(
        &self,
        id: u64,
        label: &str,
        disks: Vec<Disk>,
        state: &State,
    ) -> Option<Turn<'_>> {
        let mut lanes = lock(&self.lanes);
        lanes.push(Lane {
            id,
            rank: id,
            label: label.to_owned(),
            disks,
            running: false,
        });
        let turn = Turn { queue: self, id };
        loop {
            let behind = ahead_of(&lanes, id);
            drop(lanes);
            // Told without the lock: whoever is woken may ask the queue at once.
            if state.cancelled() {
                return None;
            }
            let start = state.wait_behind(behind.as_deref());
            lanes = lock(&self.lanes);
            if start {
                // Looked at again, as another may have taken the disk while the lock was free.
                if behind.is_none() && ahead_of(&lanes, id).is_some() {
                    continue;
                }
                if let Some(lane) = lanes.iter_mut().find(|lane| lane.id == id) {
                    lane.running = true;
                }
                return Some(turn);
            }
            if ahead_of(&lanes, id) == behind && !state.is_called() {
                lanes = self
                    .turn
                    .wait(lanes)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
}

fn waiting(lanes: &[Lane]) -> Vec<(u64, u64)> {
    let waiting = lanes.iter().filter(|lane| !lane.running);
    let mut line: Vec<_> = waiting.map(|lane| (lane.rank, lane.id)).collect();
    line.sort_unstable();
    line
}

/// The label of the job that `id` waits for: one that runs before one that waits as well.
fn ahead_of(lanes: &[Lane], id: u64) -> Option<String> {
    let me = lanes.iter().find(|lane| lane.id == id)?;
    let ahead = |lane: &&Lane| {
        lane.id != id
            && (lane.running || lane.rank < me.rank)
            && lane.disks.iter().any(|disk| me.disks.contains(disk))
    };
    let mut running = lanes.iter().filter(|lane| lane.running);
    let first = running.find(ahead).or_else(|| lanes.iter().find(ahead));
    first.map(|lane| lane.label.clone())
}
