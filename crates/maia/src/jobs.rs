//! Changes to files that are under way, and those that can be taken back.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_config::Command;
use maia_ops::undo::{Keeper, Record, Stack, Undoing};
use maia_ops::{Job, NoTrash, Outcome, Phase, Task, administrator};
use rune::{Tx, WakeKey};

use crate::app::App;
use crate::engines::Engines;
use crate::files::After;
use crate::tab::Held;

/// A question of a job, which waits until nobody types.
const ASKS: WakeKey = WakeKey::new(5);
/// How often it is looked whether somebody still does.
const ASKS_AGAIN: Duration = Duration::from_millis(400);

/// A job and what the window does once it is over.
pub struct Running {
    /// The job.
    pub job: Job,
    /// The tab in which what it made is chosen, when it still shows the folder.
    pub tab: Option<u64>,
    /// What the person was at there when it began. What they chose since stays chosen.
    pub held: Held,
    /// What is said when it went well; nothing when that can be seen.
    pub done: Option<String>,
    /// Whether what it makes is given a name next.
    pub name_it: bool,
    /// When it was started.
    pub since: Instant,
    /// What became of the question it asked last.
    pub asked: Asked,
}

/// The tab in front when something was asked for, and what the person was at in it.
#[derive(Clone)]
pub struct Began {
    tab: u64,
    held: Held,
}

impl Began {
    /// For a job that was asked for in the tab `number`. When that is closed by now, what the job
    /// makes is chosen nowhere.
    pub fn for_tab(number: u64, tab: Option<&crate::tab::Tab>) -> Self {
        Self {
            tab: number,
            held: tab.map(crate::tab::Tab::held).unwrap_or_default(),
        }
    }
}

/// What became of the last question of a job. The one it was about is not asked about by itself
/// again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Asked {
    /// It has asked nothing yet.
    #[default]
    Nothing,
    /// The question about this was closed. The card of the job still has it.
    Left(PathBuf),
    /// The question about this was answered.
    Answered(PathBuf),
    /// The question about this could not be put yet: the person was typing.
    Waits(PathBuf),
}

impl Asked {
    /// Whether it was about `from`.
    pub fn about(&self, from: &Path) -> bool {
        matches!(self, Self::Left(path) | Self::Answered(path) if path == from)
    }
}

/// All of them.
pub struct Jobs {
    /// Those under way, the oldest first.
    pub running: Vec<Running>,
    /// What can be taken back.
    pub stack: Stack,
    keeper: Keeper,
}

impl Jobs {
    /// None yet. What could be taken back when Maia was last closed is read in the background.
    pub fn new(engines: &Engines) -> Self {
        let path = engines.around.state.join("undo.json");
        let keeper = Keeper::new(path, engines.ops.trash(), &engines.bell.wake());
        Self {
            running: Vec::new(),
            stack: Stack::default(),
            keeper,
        }
    }

    /// Something was written where the lists are kept, perhaps by another window.
    pub fn look(&self) {
        self.keeper.look();
    }

    /// Writes down what can be taken back, before the window goes.
    pub fn finish(&mut self) {
        self.keeper.finish(&mut self.stack);
    }
}

impl App {
    /// Starts `task`. `done` is said once it went well, or else what the task itself has to say.
    pub fn start(&mut self, task: Task, done: Option<String>) {
        self.start_with(task, done, false);
    }

    /// The same. With `name_it` what it makes is given a name next.
    pub fn start_with(&mut self, task: Task, done: Option<String>, name_it: bool) {
        self.start_from(self.begins(), task, done, name_it);
    }

    /// What is in front of the person now, for a job that starts later.
    pub fn begins(&self) -> Began {
        Began::for_tab(self.tab().id, Some(self.tab()))
    }

    /// Starts `task`, which was asked for at `began`.
    pub fn start_from(&mut self, began: Began, task: Task, done: Option<String>, name_it: bool) {
        let job = self.engines.ops.start(task, self.settings.check_copies);
        self.watch(job, began, done, name_it);
    }

    /// Starts `task` for a person who was `told` where what it replaces is gone for good.
    pub fn start_told(&mut self, task: Task, done: Option<String>, told: NoTrash) {
        let check = self.settings.check_copies;
        let job = self.engines.ops.start_told(task, check, told);
        self.watch(job, self.begins(), done, false);
    }

    fn watch(&mut self, job: Job, began: Began, done: Option<String>, name_it: bool) {
        let written = job.task.renews();
        if !written.is_empty()
            && let Some(tab) = self.tab_known(began.tab)
        {
            tab.stay_chosen(job.id, written, &began.held);
        }
        self.jobs.running.push(Running {
            job,
            tab: Some(began.tab),
            held: began.held,
            done,
            name_it,
            since: Instant::now(),
            asked: Asked::Nothing,
        });
    }

    /// Takes in what jobs did, and lets no question of theirs take the keyboard.
    pub(crate) fn poll_work(&mut self, tx: &mut Tx) -> bool {
        let writes = tx.text_focused() || self.terminal_listens(tx);
        let changed = self.poll_jobs(writes);
        let mut all = self.jobs.running.iter();
        if all.any(|it| matches!(it.asked, Asked::Waits(_))) {
            // A field that is left tells nobody.
            tx.wake_after_key(ASKS, ASKS_AGAIN);
        }
        changed
    }

    /// Takes in what jobs did. True when there is something new to see. While the person `writes`
    /// a question does not come up: the letters would answer it.
    pub fn poll_jobs(&mut self, writes: bool) -> bool {
        let mut changed = self.jobs.keeper.pump(&mut self.jobs.stack);
        if changed {
            self.history_is_less();
        }
        changed |= self.jobs_changed();
        let mut at = 0;
        while let Some(running) = self.jobs.running.get(at) {
            if running.job.is_finished() {
                let running = self.jobs.running.remove(at);
                if !running.job.task.renews().is_empty()
                    && let Some(tab) = running.tab.and_then(|tab| self.tab_known(tab))
                {
                    tab.written_anew(running.job.id);
                }
                if let Some(outcome) = running.job.outcome() {
                    self.job_over(&running, outcome);
                }
                changed = true;
            } else {
                at += 1;
            }
        }
        if self.over.dialog.is_none() {
            changed |= self.put_question(writes);
        }
        changed
    }

    /// Puts the first question of a job that was not put yet, or says that there is one.
    fn put_question(&mut self, writes: bool) -> bool {
        let question = self.jobs.running.iter_mut().find_map(|it| {
            let Phase::Asking(clash) = it.job.progress().phase else {
                return None;
            };
            (!it.asked.about(&clash.from)).then_some((it, clash))
        });
        let Some((running, clash)) = question else {
            return false;
        };
        let words = format!("A job has a question about “{}”", clash.name());
        if !writes {
            running.asked = Asked::Nothing;
            self.notices.take_back(&words);
            let job = running.job.id;
            self.ask_clash(job, clash);
            return true;
        }
        let waits = Asked::Waits(clash.from);
        if running.asked == waits {
            return false;
        }
        running.asked = waits;
        self.notices.offer(words, "Show Jobs", Command::Transfers);
        true
    }

    /// Notes a change that can be taken back. What was offered about the one before is over.
    pub fn changed(&mut self, record: Record) {
        self.notices.end_undo();
        self.jobs.stack.record(record);
    }

    /// The change that is taken back next or, with `again`, done again, for a job.
    pub fn next_change(&mut self, again: bool) -> Option<Undoing> {
        let stack = &mut self.jobs.stack;
        let next = if again { stack.redo() } else { stack.undo() };
        if next.is_some() {
            self.notices.end_undo();
        }
        next
    }

    fn job_over(&mut self, running: &Running, mut outcome: Outcome) {
        // Too many questions already: that it failed is told then.
        let is_heard = self.can_ask_next();
        if let Some(locked) = outcome.locked.take_if(|_| is_heard) {
            // It is started again with the password, so that it failed is no news.
            self.stay_to_ask();
            let after = After::job(running);
            return self.ask_password(locked.archive, locked.wrong, after);
        }
        if !outcome.unkept.is_empty() && is_heard {
            // It is started again once the person knows, so that nothing was done is no news.
            self.stay_to_ask();
            return self.ask_unkept(running, outcome.unkept);
        }
        let administrator = administrator::available(&self.engines.around.tools);
        let transfers = &mut self.files.transfers;
        transfers.note(&running.job, &outcome, administrator);
        let done = match &running.done {
            Some(done) => outcome.with_remarks(Some(done.clone())),
            None => running.job.task.said(&outcome),
        };
        let remarks = outcome.with_remarks(None);
        let remarked = |line: String| match &remarks {
            Some(remarks) => format!("{line}. {remarks}"),
            None => line,
        };
        let Outcome {
            cancelled,
            problems,
            more_problems,
            changed,
            made,
            record,
            ..
        } = outcome;
        let offer = record.as_ref().and_then(offer);
        if let Some(record) = record {
            self.changed(record);
        }
        self.look_again(&changed.arrived, &changed.left, &changed.gone);
        self.look_at_shelf();
        if let Some(tab) = running.tab.filter(|_| !made.is_empty()) {
            self.choose_made(tab, &made, running);
        }
        let failed = problems.len() + more_problems;
        if let Some(first) = problems.first() {
            let more = failed - 1;
            let words = if more == 0 {
                first.to_string()
            } else {
                format!("{first}, and {} more", maia_base::say::number(more as u64))
            };
            self.notices.complain(remarked(words));
        } else if cancelled {
            self.notices.say(remarked("Cancelled".into()));
        } else if let Some(done) = done {
            match offer {
                Some((label, command)) => self.notices.done_with(done, label, command),
                None => self.notices.done(done),
            }
        }
    }

    /// Lists show anew the folders that something came into or left, and `gone` no longer.
    fn look_again(&mut self, arrived: &[PathBuf], left: &[PathBuf], gone: &[PathBuf]) {
        let folders = || arrived.iter().chain(left);
        for tab in self
            .panels
            .iter_mut()
            .flat_map(crate::panel::Panel::tabs_mut)
        {
            if !gone.is_empty() {
                tab.forget(gone);
                if gone.iter().any(|gone| tab.path.starts_with(gone)) {
                    tab.look_up(&self.engines.shop);
                }
            }
            for folder in folders() {
                tab.changed(folder, &self.rules, &self.engines.shop);
            }
            tab.came(arrived, &self.rules, &self.engines.shop);
        }
        for folder in folders() {
            self.engines.totals.forget(folder);
        }
    }

    /// The tab of this number, when it is still open.
    pub fn tab_known(&mut self, tab: u64) -> Option<&mut crate::tab::Tab> {
        let panels = self.panels.iter_mut();
        let mut tabs = panels.flat_map(crate::panel::Panel::tabs_mut);
        tabs.find(|known| known.id == tab)
    }

    /// Chooses what was made, in the tab it was asked for in when that still shows its folder.
    fn choose_made(&mut self, tab: u64, made: &[PathBuf], running: &Running) {
        let folder = made
            .first()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf);
        let is_covered = self.over.popup.is_some() || self.over.dialog.is_some();
        let tabs = self
            .panels
            .iter_mut()
            .flat_map(crate::panel::Panel::tabs_mut);
        let Some(tab) = tabs.into_iter().find(|known| known.id == tab) else {
            return;
        };
        if folder.as_deref() != Some(tab.path.as_path()) || tab.smart.is_some() {
            return;
        }
        // Whoever has a menu open chose what it is about, and sees it by the menu alone.
        if is_covered {
            return;
        }
        // A copy may take an hour. The next Delete is for what is chosen now, not for its copies.
        if !tab.still_holds(&running.held) {
            return;
        }
        tab.choose_when_read(made);
        if running.name_it {
            self.underway.name_next = made.first().cloned();
        }
    }
}

/// What can be done about a change once it is noted: the words on the button, and the command.
fn offer(record: &Record) -> Option<(&'static str, Command)> {
    match record {
        Record::Undone(None) | Record::Redone(None) | Record::Untried => None,
        Record::Undone(Some(_)) => Some(("Redo", Command::Redo)),
        Record::New(_) | Record::Redone(Some(_)) | Record::Renewed(..) => {
            Some(("Undo", Command::Undo))
        }
    }
}
