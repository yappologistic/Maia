//! Jobs: a task given to the engine runs on a thread of its own and is watched through its
//! [`Job`]: how far it is, what it asks, and in the end what came of it.

pub(crate) mod clash;
pub(crate) mod disks;
mod fresh;
pub(crate) mod outcome;
pub(crate) mod program;
pub(crate) mod queue;
mod said;
mod small;
pub(crate) mod state;
pub(crate) mod task;
#[cfg(test)]
mod tests;
pub(crate) mod words;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::folder::answers_by_file;
use maia_base::names;
use maia_base::tool::Tools;
use maia_base::work::{lock, start};

use crate::archive::Archives;
use crate::copy::{Copier, Failure, Purpose};
use crate::landing::unkept;
use crate::measure::Size;
use crate::trash::{NoTrash, Trash};

pub use clash::{Answer, Clash, Conflict, clashes, compared};
pub use outcome::{Changed, Locked, Note, Outcome, Problem, Reason, Remark};
pub use state::{Count, Phase, Progress};
pub use task::Task;
pub(crate) use words::counted;
pub use words::{Label, Verb, amount, named, summary, time_left};

use queue::Queue;
pub(crate) use small::{Along, is_folder, throw_away};
use state::State;

/// Does what changes files. One for the whole window; clones share the line of waiting jobs.
#[derive(Clone, Debug)]
pub struct Engine {
    trash: Trash,
    tools: Tools,
    archives: Archives,
    wake: Wake,
    queue: Arc<Queue>,
    next: Arc<AtomicU64>,
    shares: Arc<AtomicBool>,
}

impl Engine {
    /// An engine that throws away into `trash`, runs programs from `tools`, and calls `wake`
    /// whenever one of its jobs has something new to show.
    pub fn new(trash: Trash, tools: Tools, wake: Wake) -> Self {
        Self {
            trash,
            archives: Archives::new(tools.clone()),
            tools,
            wake,
            queue: Arc::default(),
            next: Arc::new(AtomicU64::new(1)),
            shares: Arc::new(AtomicBool::new(true)),
        }
    }

    /// One that reads and writes archives itself, as on a system whose bsdtar takes only some names.
    #[cfg(test)]
    pub(crate) fn own(mut self) -> Self {
        self.archives = self.archives.own();
        self
    }

    /// Starts `task`. When it moves data and another job uses the disk, it waits for its turn.
    /// With `check`, what it copies is read back from the disk and compared.
    ///
    /// Nothing is done when something would be deleted because its place is taken and its disk has no
    /// trash: the outcome says where that is [`unkept`](Outcome::unkept).
    pub fn start(&self, task: Task, check: bool) -> Job {
        self.start_told(task, check, NoTrash::default())
    }

    /// The same, for a person who was `told` that what is replaced there is gone for good.
    pub fn start_told(&self, task: Task, check: bool, told: NoTrash) -> Job {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let label = task.label();
        let state = Arc::new(State::new(self.wake.clone()));
        state.tell(told);
        // Known before it starts, for the card of one that waits.
        state.items.set_total(task.count());
        let task = Arc::new(task);
        let job = Job {
            id,
            label,
            task,
            state,
            outcome: Arc::default(),
            queue: Arc::clone(&self.queue),
        };
        let (engine, running) = (self.clone(), job.clone());
        if start("job", move || engine.run(&running, check)).is_none() {
            let error = std::io::Error::other("the system has no thread to give");
            job.state.problem(Path::new(&job.label.what), &error);
            job.end(job.task.not_begun());
        }
        job
    }

    fn run(&self, job: &Job, check: bool) {
        // Should the work panic, the job still ends, and gives up its turn.
        let mut ending = Ending {
            job,
            outcome: job.task.not_begun(),
        };
        let disks = job.task.disks();
        let turn = if disks.is_empty() {
            job.state.wait_behind(None);
            None
        } else {
            let doing = job.label.doing();
            let turn = self.queue.take_turn(job.id, &doing, disks, &job.state);
            if turn.is_none() {
                return;
            }
            turn
        };
        let work = Work {
            state: &job.state,
            trash: &self.trash,
            tools: &self.tools,
            archives: &self.archives,
            check,
            shares: self.shares.load(Ordering::Relaxed),
        };
        ending.outcome = match untold(&job.task, &work) {
            Some(outcome) => outcome,
            None => job.task.run(&work),
        };
        // Whoever unmounts the disk now is not to be told that Maia uses it.
        self.trash.let_go();
        // The next in line may go on before this one is said to be over.
        drop(turn);
    }

    /// Has every copy take its own room on the disk from now on, and so its time. One that shares
    /// the room of its original is there at once, and nobody sees it on its way.
    pub fn never_share(&self) {
        self.shares.store(false, Ordering::Relaxed);
    }

    /// Jobs that hold their disks now.
    pub fn running(&self) -> Vec<u64> {
        self.queue.running()
    }

    /// Jobs that wait for their turn, the next one first.
    pub fn waiting(&self) -> Vec<u64> {
        self.queue.waiting()
    }

    /// Puts the waiting job `id` before the waiting job `before`, or last.
    pub fn move_to(&self, id: u64, before: Option<u64>) {
        self.queue.move_to(id, before);
    }

    /// The trash it throws away into.
    pub fn trash(&self) -> &Trash {
        &self.trash
    }

    /// The archives it knows: what is in them, and the passwords given for them.
    pub fn archives(&self) -> &Archives {
        &self.archives
    }

    /// The programs it runs.
    pub fn tools(&self) -> &Tools {
        &self.tools
    }
}

/// What comes of `task` when it would delete something that the person was not told of.
fn untold(task: &Task, work: &Work<'_>) -> Option<Outcome> {
    let places = task.replaces();
    let mut none = NoTrash::of(work.trash, places.iter().map(PathBuf::as_path));
    none.leave_out(&work.state.told());
    if none.is_empty() {
        return None;
    }
    work.state.problem(places.first()?, &unkept());
    Some(Outcome {
        unkept: none,
        ..Outcome::default()
    })
}

struct Ending<'a> {
    job: &'a Job,
    outcome: Outcome,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.job.end(std::mem::take(&mut self.outcome));
    }
}

/// A job under way, or over; clones watch the same one. Dropping it lets the job go on
/// unwatched, unless it was told to [`cancel`](Self::cancel).
#[derive(Clone, Debug)]
pub struct Job {
    /// Its number, by which the engine's line knows it.
    pub id: u64,
    /// What it does.
    pub label: Label,
    /// What it was given.
    pub task: Arc<Task>,
    state: Arc<State>,
    outcome: Arc<Mutex<Option<Outcome>>>,
    queue: Arc<Queue>,
}

impl Job {
    /// How it stands now. Cheap: for every frame it is shown on.
    pub fn progress(&self) -> Progress {
        self.state.progress()
    }

    /// Whether it is over.
    pub fn is_finished(&self) -> bool {
        lock(&self.outcome).is_some()
    }

    /// What came of it, once it is over.
    pub fn outcome(&self) -> Option<Outcome> {
        lock(&self.outcome).clone()
    }

    /// Waits until it is over. For a thread that may wait, which the frame's may not.
    pub fn wait(&self) -> Outcome {
        self.state.wait_finished();
        self.outcome().unwrap_or_default()
    }

    /// Has it stand still until [`resume`](Self::resume). It keeps its disk.
    pub fn pause(&self) {
        self.state.pause(true);
    }

    /// Has it go on.
    pub fn resume(&self) {
        self.state.pause(false);
    }

    /// Whether it was told to stand still.
    pub fn is_paused(&self) -> bool {
        self.state.is_paused()
    }

    /// Stops it. What is half done is taken away again, what is whole stays.
    pub fn cancel(&self) {
        self.state.cancel();
        self.queue.poke();
    }

    /// Has it start without waiting for its turn.
    pub fn start_now(&self) {
        self.state.start_now();
        self.queue.poke();
    }

    /// Answers the clash it [asks](Phase::Asking) about.
    pub fn answer(&self, answer: Answer) {
        self.state.answer(answer);
    }

    fn end(&self, mut outcome: Outcome) {
        let mut ledger = lock(&self.state.ledger);
        outcome.cancelled = self.state.cancelled();
        outcome.problems = std::mem::take(&mut ledger.problems);
        outcome.more_problems = ledger.more_problems;
        outcome.remarks = std::mem::take(&mut ledger.remarks);
        outcome.more_remarks = ledger.more_remarks;
        outcome.locked = ledger.locked.take();
        drop(ledger);
        *lock(&self.outcome) = Some(outcome);
        self.state.finish();
    }
}

/// What a running job works with.
pub(crate) struct Work<'a> {
    pub(crate) state: &'a State,
    pub(crate) trash: &'a Trash,
    pub(crate) tools: &'a Tools,
    pub(crate) archives: &'a Archives,
    /// Copies are read back.
    pub(crate) check: bool,
    /// A copy may have its bytes where the original has them, on disks that can do that.
    pub(crate) shares: bool,
}

impl<'a> Work<'a> {
    /// All there is to copy is `size`.
    pub(crate) fn expect(&self, size: Size) {
        self.state.bytes.set_total(self.weighed(size.bytes));
        self.state.files.set_total(size.files);
    }

    /// So much more turned up to copy.
    pub(crate) fn expect_more(&self, size: Size) {
        self.state.bytes.add_total(self.weighed(size.bytes));
        self.state.files.add_total(size.files);
    }

    /// A byte that is read back is handled twice.
    fn weighed(&self, bytes: u64) -> u64 {
        if self.check { 2 * bytes } else { bytes }
    }

    /// A copier for between the disks of `paths`.
    pub(crate) fn copier<'p>(
        &self,
        purpose: Purpose,
        paths: impl Iterator<Item = &'p Path>,
    ) -> Copier<'a> {
        let mut last = Path::new("");
        // What is chosen lies in few folders, and one path of each tells its disk.
        let paths = paths.filter(|path| {
            let folder = path.parent().unwrap_or(path);
            folder != std::mem::replace(&mut last, folder)
        });
        let paths: Vec<&Path> = paths.collect();
        let at_once = disks::at_once(&disks::disks_of(paths.iter().copied()));
        let by_file = paths.last().is_some_and(|path| answers_by_file(path));
        let copier = Copier::new(self.state, purpose, self.check, at_once).settle_each(by_file);
        if !self.shares {
            copier.never_share();
        }
        copier
    }

    /// Notes that `item` could not be done.
    pub(crate) fn fail(&self, item: &Path, failure: &Failure) {
        self.state.problem_of(item, &failure.path, &failure.error);
    }
}

/// The last part of a path, for showing.
pub(crate) fn name_of(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    let name = path.file_name().unwrap_or(path.as_os_str());
    names::shown(name)
}
