//! What a running job shares with whoever watches it: counters the workers add to without a lock,
//! the phase it is in, and what the person asked of it.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::names;
use maia_base::work::{Cancel, lock};

use super::clash::{Answer, Clash};
use super::fresh::Fresh;
use super::outcome::{Ledger, Note, Problem, Remark};
use crate::trash::NoTrash;

/// The least time between two wakes for progress: more often than this nobody can see.
const BETWEEN_WAKES: u64 = 40;
/// [`State::within`] when the job cannot say how far into an item it is.
const UNKNOWN: u32 = u32::MAX;

/// What a job is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Another job uses the disk; this is that job's label.
    Waiting(String),
    /// At work.
    Working,
    /// Stopped by the person, to go on when told.
    Paused,
    /// Stopped at a name that is taken, waiting for [`answer`](super::Job::answer).
    Asking(Clash),
    /// Everything is written; the disk is still taking it in.
    Settling,
    /// Over. The outcome says how it went.
    Finished,
}

/// How far something is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// Done so far.
    pub done: u64,
    /// All there is, as far as is known by now.
    pub total: u64,
}

/// How a job stands at one moment. Taking it copies a few numbers and a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// What it is doing.
    pub phase: Phase,
    /// The name of what is at hand.
    pub current: String,
    /// Bytes handled. A copy that is read back counts each byte twice.
    pub bytes: Count,
    /// The things the job was given.
    pub items: Count,
    /// Files, those inside folders too.
    pub files: Count,
    /// How far into the item at hand a job is that cannot count bytes, from 0 to 1.
    pub within: Option<f32>,
    /// What went wrong so far.
    pub problems: usize,
    /// Time spent at work: without waiting for a turn, for an answer or while paused. The speed
    /// is the bytes over this.
    pub active: Duration,
}

/// A counter of the two numbers of a [`Count`].
#[derive(Debug, Default)]
pub(crate) struct Tally {
    done: AtomicU64,
    total: AtomicU64,
}

impl Tally {
    pub(crate) fn add_total(&self, n: u64) {
        self.total.fetch_add(n, Ordering::Relaxed);
    }

    pub(crate) fn set_total(&self, n: u64) {
        self.total.store(n, Ordering::Relaxed);
    }

    pub(crate) fn set_done(&self, n: u64) {
        self.done.store(n, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> Count {
        Count {
            done: self.done.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug)]
struct Inner {
    phase: Phase,
    current: String,
    start_now: bool,
    answer: Option<Answer>,
    /// When it began to work.
    begun: Option<Instant>,
    /// Since when it stands still.
    still_since: Option<Instant>,
    still: Duration,
    /// How long it worked, once it is over.
    worked: Option<Duration>,
}

pub(crate) struct State {
    pub(crate) bytes: Tally,
    pub(crate) items: Tally,
    pub(crate) files: Tally,
    within: AtomicU32,
    cancel: Cancel,
    paused: AtomicBool,
    problems: AtomicU64,
    inner: Mutex<Inner>,
    /// Told when the person asks something of the job.
    asked: Condvar,
    pub(crate) ledger: Mutex<Ledger>,
    fresh: Mutex<Fresh>,
    /// Where the person knows that what is replaced is gone for good.
    told: Mutex<Arc<NoTrash>>,
    wake: Wake,
    born: Instant,
    /// Milliseconds from `born` to the last wake and the last name.
    woken: AtomicU64,
    named: AtomicU64,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("progress", &self.progress())
            .finish_non_exhaustive()
    }
}

impl State {
    pub(crate) fn new(wake: Wake) -> Self {
        Self::cancelled_by(wake, &Cancel::new())
    }

    /// One that ends with `cancel`, for work that is no job of its own.
    pub(crate) fn cancelled_by(wake: Wake, cancel: &Cancel) -> Self {
        Self {
            bytes: Tally::default(),
            items: Tally::default(),
            files: Tally::default(),
            within: AtomicU32::new(UNKNOWN),
            cancel: cancel.clone(),
            paused: AtomicBool::new(false),
            problems: AtomicU64::new(0),
            inner: Mutex::new(Inner {
                phase: Phase::Working,
                current: String::new(),
                start_now: false,
                answer: None,
                begun: None,
                still_since: None,
                still: Duration::ZERO,
                worked: None,
            }),
            asked: Condvar::new(),
            ledger: Mutex::default(),
            fresh: Mutex::default(),
            told: Mutex::default(),
            wake,
            born: Instant::now(),
            woken: AtomicU64::new(0),
            named: AtomicU64::new(0),
        }
    }

    // What the person asks.

    pub(crate) fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
        self.poke();
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub(crate) fn cancel(&self) {
        self.cancel.cancel();
        self.poke();
    }

    pub(crate) fn start_now(&self) {
        lock(&self.inner).start_now = true;
        self.poke();
    }

    pub(crate) fn answer(&self, answer: Answer) {
        let mut inner = lock(&self.inner);
        // An answer to a question that is gone must not answer the next one.
        if matches!(inner.phase, Phase::Asking(_)) {
            inner.answer = Some(answer);
        }
        drop(inner);
        self.asked.notify_all();
    }

    fn poke(&self) {
        // Taken so that a worker between its look and its wait does not miss this.
        drop(lock(&self.inner));
        self.asked.notify_all();
        self.wake.wake();
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// The signal itself, for a program that runs for the job.
    pub(crate) fn cancel_signal(&self) -> &Cancel {
        &self.cancel
    }

    // What the workers tell.

    /// Stands still while the job is paused. True once it is cancelled.
    pub(crate) fn stop(&self) -> bool {
        if self.is_paused() && !self.cancelled() {
            self.stand_still(Phase::Paused);
            let mut inner = lock(&self.inner);
            while self.is_paused() && !self.cancelled() {
                inner = self
                    .asked
                    .wait(inner)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            self.go_on(inner);
        }
        self.cancelled()
    }

    /// `stop` as an error, for the inside of a copy.
    pub(crate) fn check(&self) -> std::io::Result<()> {
        if self.stop() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }

    fn stand_still(&self, phase: Phase) {
        let mut inner = lock(&self.inner);
        inner.phase = phase;
        inner.answer = None;
        inner.still_since.get_or_insert_with(Instant::now);
        // Whoever is woken may look at the job at once.
        drop(inner);
        self.wake.wake();
    }

    fn go_on(&self, mut inner: MutexGuard<'_, Inner>) {
        if let Some(since) = inner.still_since.take() {
            inner.still += since.elapsed();
        }
        inner.phase = Phase::Working;
        drop(inner);
        self.wake.wake();
    }

    /// Shows a clash and waits for its answer; `None` when the job is cancelled instead.
    pub(crate) fn ask(&self, clash: Clash) -> Option<Answer> {
        self.stand_still(Phase::Asking(clash));
        let mut inner = lock(&self.inner);
        let answer = loop {
            if self.cancelled() {
                break None;
            }
            if let Some(answer) = inner.answer.take() {
                break Some(answer);
            }
            inner = self
                .asked
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner);
        };
        self.go_on(inner);
        answer
    }

    /// Whether the person wants it to stop waiting for its turn, to start or to be cancelled.
    pub(crate) fn is_called(&self) -> bool {
        self.cancelled() || lock(&self.inner).start_now
    }

    /// Shows that it waits behind the job labelled `behind`. True when it can start: behind
    /// nothing, or told to anyway.
    pub(crate) fn wait_behind(&self, behind: Option<&str>) -> bool {
        let mut inner = lock(&self.inner);
        let Some(behind) = behind.filter(|_| !inner.start_now) else {
            inner.begun = Some(Instant::now());
            inner.phase = Phase::Working;
            drop(inner);
            self.wake.wake();
            return true;
        };
        if !matches!(&inner.phase, Phase::Waiting(now) if now == behind) {
            inner.phase = Phase::Waiting(behind.to_owned());
            drop(inner);
            self.wake.wake();
        }
        false
    }

    pub(crate) fn settling(&self) {
        lock(&self.inner).phase = Phase::Settling;
        self.wake.wake();
    }

    pub(crate) fn working(&self) {
        lock(&self.inner).phase = Phase::Working;
        self.wake.wake();
    }

    pub(crate) fn finish(&self) {
        let mut inner = lock(&self.inner);
        inner.worked = Some(inner.active());
        inner.phase = Phase::Finished;
        drop(inner);
        self.asked.notify_all();
        self.wake.wake();
    }

    pub(crate) fn wait_finished(&self) {
        let mut inner = lock(&self.inner);
        while inner.phase != Phase::Finished {
            inner = self
                .asked
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    pub(crate) fn add_bytes(&self, n: u64) {
        self.bytes.done.fetch_add(n, Ordering::Relaxed);
        self.tick();
    }

    pub(crate) fn file_done(&self) {
        self.files.done.fetch_add(1, Ordering::Relaxed);
        self.tick();
    }

    pub(crate) fn item_done(&self) {
        self.items.done.fetch_add(1, Ordering::Relaxed);
        self.within.store(UNKNOWN, Ordering::Relaxed);
        self.tick();
    }

    /// Whether `BETWEEN_WAKES` have passed since `last`, which is then now. One thread is told so.
    fn due(&self, last: &AtomicU64) -> bool {
        let now = self.born.elapsed().as_millis() as u64;
        let before = last.load(Ordering::Relaxed);
        now >= before + BETWEEN_WAKES
            && last
                .compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
    }

    pub(crate) fn tick(&self) {
        if self.due(&self.woken) {
            self.wake.wake();
        }
    }

    /// The name at hand, for things that come by the thousand: only a few a second are kept.
    pub(crate) fn passing(&self, name: &OsStr) {
        if self.due(&self.named) {
            lock(&self.inner).current = names::shown(name);
        }
    }

    pub(crate) fn current(&self, name: impl Into<String>) {
        lock(&self.inner).current = name.into();
        self.tick();
    }

    /// `current`, by the last part of a path.
    pub(crate) fn current_path(&self, path: &Path) {
        self.current(super::name_of(path));
    }

    /// How far into the item at hand the job is.
    pub(crate) fn within(&self, part: Option<f32>) {
        let part = part.map_or(UNKNOWN, |part| part.clamp(0.0, 1.0).to_bits());
        self.within.store(part, Ordering::Relaxed);
        self.tick();
    }

    /// Notes what went wrong with `path`.
    pub(crate) fn problem(&self, path: &Path, error: &std::io::Error) {
        self.problem_of(path, path, error);
    }

    /// Notes what went wrong at `path`, which is part of the job's `item`.
    pub(crate) fn problem_of(&self, item: &Path, path: &Path, error: &std::io::Error) {
        // Not the job's failure but the person's wish, which the outcome says once.
        if self.cancelled() && error.kind() == std::io::ErrorKind::Interrupted {
            return;
        }
        self.problems.fetch_add(1, Ordering::Relaxed);
        lock(&self.ledger).problem(Problem::new(item, path, error));
    }

    /// Notes that something came to `path`.
    pub(crate) fn came(&self, path: &Path) {
        lock(&self.fresh).add(path);
    }

    /// Whether what is at `path` came there with this job.
    pub(crate) fn is_fresh(&self, path: &Path) -> bool {
        lock(&self.fresh).has(path)
    }

    /// The person was told this, and said to go on.
    pub(crate) fn tell(&self, none: NoTrash) {
        Arc::make_mut(&mut *lock(&self.told)).join(none);
    }

    /// Where the person knows that what is replaced is gone for good.
    pub(crate) fn told(&self) -> Arc<NoTrash> {
        Arc::clone(&lock(&self.told))
    }

    /// Notes what is to be known about `path`, though nothing went wrong.
    pub(crate) fn remark(&self, path: &Path, what: Note) {
        lock(&self.ledger).remark(Remark {
            path: path.to_path_buf(),
            what,
        });
    }

    pub(crate) fn progress(&self) -> Progress {
        let inner = lock(&self.inner);
        let within = self.within.load(Ordering::Relaxed);
        Progress {
            phase: inner.phase.clone(),
            current: inner.current.clone(),
            bytes: self.bytes.get(),
            items: self.items.get(),
            files: self.files.get(),
            within: (within != UNKNOWN).then(|| f32::from_bits(within)),
            problems: self.problems.load(Ordering::Relaxed) as usize,
            active: inner.worked.unwrap_or_else(|| inner.active()),
        }
    }
}

impl Inner {
    fn active(&self) -> Duration {
        let Some(begun) = self.begun else {
            return Duration::ZERO;
        };
        let still = self.still
            + self
                .still_since
                .map_or(Duration::ZERO, |since| since.elapsed());
        begun.elapsed().saturating_sub(still)
    }
}
