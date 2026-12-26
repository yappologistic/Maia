//! The jobs that change files, seen: a chip at the corner of the window while there are any, and
//! the panel it opens. There they are stopped for a while, put in another order, given up, asked
//! about, and what went wrong with them is told and can be done again.

mod card;
mod chip;
mod panel;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;

use maia_ops::{Job, Label, Outcome, Phase, Problem, Reason, Remark, Task, administrator, summary};
use rune::{Tx, WakeKey};

use super::again;
use crate::app::App;
use crate::jobs::Running;

pub use chip::chip;

const LATER: WakeKey = WakeKey::new(20);
/// Jobs shorter than this are not seen: a chip that comes and goes at once only startles.
pub const SEEN_AFTER: Duration = Duration::from_millis(400);
/// Jobs that took longer than this are listed when they are over, even when all went well.
const WORTH_TELLING: Duration = Duration::from_secs(2);
/// Jobs that are over and still listed.
const MOST_ENDED: usize = 12;
/// How wide the panel is.
const WIDE: f32 = 400.0;

/// A job that is over.
pub struct Ended {
    /// Its number.
    pub id: u64,
    /// What it did.
    pub label: Label,
    /// The person ended it.
    pub cancelled: bool,
    /// What went wrong, as far as it was kept.
    pub problems: Vec<Problem>,
    /// What there is to know though it went well, as far as it was kept.
    pub remarks: Vec<Remark>,
    /// Problems and remarks beyond those.
    pub more: usize,
    /// What is left to be done, to try it again.
    pub again: Option<Task>,
    /// What an administrator could do of it.
    pub refused: Option<administrator::Errand>,
}

/// The jobs that are over, and how the panel stands.
#[derive(Default)]
pub struct Transfers {
    /// The newest first.
    pub ended: VecDeque<Ended>,
    /// Problems nobody has looked at yet.
    pub unseen: usize,
    drawn: Vec<Drawn>,
}

impl Transfers {
    /// Keeps what came of `job`, when that is worth telling.
    pub fn note(&mut self, job: &Job, outcome: &Outcome, administrator: bool) {
        let failed = outcome.problems.len() + outcome.more_problems;
        let long = job.progress().active >= WORTH_TELLING;
        if failed == 0 && outcome.remarks.is_empty() && !long {
            return;
        }
        let refused = outcome.refused(Reason::Denied);
        let refused = (administrator && !refused.is_empty())
            .then(|| again::as_administrator(&job.task, &refused))
            .flatten();
        self.unseen += failed;
        self.ended.push_front(Ended {
            id: job.id,
            label: job.label.clone(),
            cancelled: outcome.cancelled,
            problems: outcome.problems.clone(),
            remarks: outcome.remarks.clone(),
            more: outcome.more_problems + outcome.more_remarks,
            again: again::what_failed(&job.task, outcome),
            refused,
        });
        self.ended.truncate(MOST_ENDED);
    }
}

/// The jobs that are seen: those that last.
pub fn seen(app: &App) -> impl Iterator<Item = &Running> {
    app.jobs.running.iter().filter(|it| {
        it.since.elapsed() >= SEEN_AFTER || matches!(it.job.progress().phase, Phase::Asking(_))
    })
}

/// How far the job is that puts something into `folder`, when it lasts.
pub fn work_into(app: &App, folder: &Path) -> Option<f32> {
    let mut jobs = seen(app).map(|it| &it.job);
    let job = jobs.find(|job| match &*job.task {
        Task::Copy(it) | Task::Move(it) => it.into == folder,
        Task::Extract { into, .. } => into == folder,
        _ => false,
    })?;
    summary(std::slice::from_ref(job)).map(|(_, part)| part)
}

/// What the panel and the chip show of a job, to tell whether that has changed.
#[derive(Debug, PartialEq)]
struct Drawn {
    id: u64,
    phase: Phase,
    /// In parts as small as can be seen on the bar.
    part: u32,
    words: [String; 3],
}

impl App {
    /// Has the window look again once a job that has just begun is to be seen.
    pub fn jobs_later(&self, tx: &mut Tx) {
        let age = self.jobs.running.iter().map(|it| it.since.elapsed()).min();
        if let Some(rest) = age.and_then(|age| SEEN_AFTER.checked_sub(age)) {
            tx.wake_after_key(LATER, rest);
        }
    }

    /// Whether there is something new to see of the jobs. Told once.
    pub fn jobs_changed(&mut self) -> bool {
        let now: Vec<Drawn> = seen(self)
            .map(|it| {
                let now = it.job.progress();
                #[expect(clippy::cast_possible_truncation, reason = "it is 400 at most")]
                #[expect(clippy::cast_sign_loss, reason = "a part is never below 0")]
                let part = (now.part() * WIDE) as u32;
                Drawn {
                    id: it.job.id,
                    part,
                    words: [now.pace(), now.amount(), now.current.clone()],
                    phase: now.phase,
                }
            })
            .collect();
        let changed = now != self.files.transfers.drawn;
        self.files.transfers.drawn = now;
        changed
    }
}
