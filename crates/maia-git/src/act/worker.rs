//! Changes that were asked for from anywhere, made one after the other in each work tree.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::Wake;

use super::{Op, Refused, run};
use crate::guard::OwnProgram;
use crate::job::{Job, Outcome};
use crate::repository::Repository;

/// Changes that wait in all. More than a person can ask for before the first is done.
const MOST_WAITING: usize = 64;

type SharedTrash = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// Makes changes in the background, one at a time in each work tree, so that they never find
/// the index locked by each other. They are seen through even when this is dropped.
pub struct Changes {
    running: Vec<(Asked, Job<Result<String, Refused>>)>,
    waiting: VecDeque<(Asked, Vec<OwnProgram>, Box<dyn Send>)>,
    trash: SharedTrash,
    wake: Wake,
}

/// A change that was asked for.
struct Asked {
    repository: Repository,
    op: Op,
    title: String,
    _told: Box<dyn Send>,
}

/// A change that is done, or was refused.
#[derive(Debug)]
pub struct Finished {
    /// The work tree it was made in.
    pub repository: Repository,
    /// The change.
    pub op: Op,
    /// What it was asked for as, to head its trouble: "Couldn't switch to docs".
    pub title: String,
    /// What came of it.
    pub result: Result<String, Refused>,
}

impl std::fmt::Debug for Changes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Changes")
            .field("running", &self.running.len())
            .field("waiting", &self.waiting.len())
            .finish_non_exhaustive()
    }
}

impl Changes {
    /// `trash` moves a file to the trash; it is called on a worker.
    pub fn new(
        trash: impl Fn(&Path) -> io::Result<()> + Send + Sync + 'static,
        wake: Wake,
    ) -> Self {
        Self {
            running: Vec::new(),
            waiting: VecDeque::new(),
            trash: Arc::new(trash),
            wake,
        }
    }

    /// Asks for a change. `agreed` is as for [`run`]. What is `held` is let go of when it is over:
    /// the first by the thread that makes it, the second once [`finished`](Self::finished) told of
    /// it. False when too many wait already.
    pub fn ask(
        &mut self,
        repository: &Repository,
        op: Op,
        title: impl Into<String>,
        agreed: Vec<OwnProgram>,
        held: (impl Send + 'static, impl Send + 'static),
    ) -> bool {
        if self.waiting.len() >= MOST_WAITING {
            return false;
        }
        let asked = Asked {
            repository: repository.clone(),
            op,
            title: title.into(),
            _told: Box::new(held.1),
        };
        self.waiting.push_back((asked, agreed, Box::new(held.0)));
        self.start();
        true
    }

    fn is_running(&self, root: &Path) -> bool {
        self.running
            .iter()
            .any(|(a, _)| a.repository.root() == root)
    }

    /// Starts the first of those that wait in every work tree where nothing runs.
    fn start(&mut self) {
        let mut waiting = std::mem::take(&mut self.waiting);
        while let Some((asked, agreed, held)) = waiting.pop_front() {
            if self.is_running(asked.repository.root()) {
                self.waiting.push_back((asked, agreed, held));
                continue;
            }
            let (repository, op) = (asked.repository.clone(), asked.op.clone());
            let trash = self.trash.clone();
            let job = Job::change("git change", &self.wake, move |cancel| {
                let result = run(&repository.until(cancel), &op, &agreed, &*trash);
                drop(held);
                result
            });
            self.running.push((asked, job));
        }
    }

    /// The changes that are done since the last time.
    pub fn finished(&mut self) -> Vec<Finished> {
        let mut done = Vec::new();
        for (asked, mut job) in std::mem::take(&mut self.running) {
            let result = match job.take() {
                Outcome::Working => {
                    self.running.push((asked, job));
                    continue;
                }
                Outcome::Done(result) => result,
                Outcome::Lost => Err(Refused::because("The system has no thread left for it")),
            };
            done.push(Finished {
                repository: asked.repository,
                op: asked.op,
                title: asked.title,
                result,
            });
        }
        self.start();
        done
    }

    /// Whether something is changing, or about to, in the work tree at `root`.
    pub fn is_busy(&self, root: &Path) -> bool {
        self.is_running(root)
            || self
                .waiting
                .iter()
                .any(|(a, ..)| a.repository.root() == root)
    }

    /// What to say of the work tree at `root` meanwhile: "Pushing\u{2026}". Only for what takes
    /// its time.
    pub fn doing(&self, root: &Path) -> Option<&'static str> {
        let here = self
            .running
            .iter()
            .find(|(a, _)| a.repository.root() == root);
        here.and_then(|(asked, _)| asked.op.doing())
    }

    /// Stops what runs in the work tree at `root`: a push over a line that hangs, or a hook
    /// without end.
    pub fn stop(&self, root: &Path) {
        let here = self
            .running
            .iter()
            .filter(|(a, _)| a.repository.root() == root);
        here.for_each(|(_, job)| job.stop());
    }

    /// Lets go of those that wait, and stops the ones that take their time. The others are done
    /// in a moment, and half of one helps nobody.
    pub fn wind_up(&mut self) {
        self.waiting.clear();
        let long = |(asked, _): &&(Asked, _)| asked.op.doing().is_some();
        let long = self.running.iter().filter(long);
        long.for_each(|(_, job)| job.stop());
    }

    /// The work trees where something runs.
    pub fn busy(&self) -> impl Iterator<Item = PathBuf> {
        self.running
            .iter()
            .map(|(a, _)| a.repository.root().to_owned())
    }
}
