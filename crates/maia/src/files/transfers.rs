//! The jobs that change files, seen: a chip at the corner of the window while there are any, and
//! the panel it opens. There they are stopped for a while, put in another order, given up, asked
//! about, and what went wrong with them is told and can be done again.

mod card;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;

use maia_ops::{Job, Label, Outcome, Phase, Problem, Reason, Remark, Task, administrator, summary};
use maia_ui::{Button, IconButton, Kind, Look, hairline, hint, icons, line, meter, style};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, WakeKey};

use super::again;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::frame::Rect;
use crate::jobs::Running;

const LATER: WakeKey = WakeKey::new(20);
/// Jobs shorter than this are not seen: a chip that comes and goes at once only startles.
pub const SEEN_AFTER: Duration = Duration::from_millis(400);
/// Jobs that took longer than this are listed when they are over, even when all went well.
const WORTH_TELLING: Duration = Duration::from_secs(2);
/// Jobs that are over and still listed.
const MOST_ENDED: usize = 12;
/// The key of the list in it.
const LIST: &str = "transfers/list";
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

fn is_asking(app: &App) -> bool {
    app.jobs
        .running
        .iter()
        .any(|it| matches!(it.job.progress().phase, Phase::Asking(_)))
}

/// The sign and the words of the chip, and what is said of it aloud. None when there is nothing to
/// tell.
fn state(app: &App, narrow: bool) -> Option<(El, String, String)> {
    let c = &app.look.colors;
    let jobs: Vec<Job> = seen(app).map(|it| it.job.clone()).collect();
    let problems = app.files.transfers.unseen;
    let sign = |icon, color| rune::icon(icon, 14.0).color(color);
    if is_asking(app) {
        let words = if narrow {
            "Question"
        } else {
            "A question for you"
        };
        Some((
            sign(&icons::CIRCLE_QUESTION_MARK, c.accent_text),
            words.to_owned(),
            "A job has a question".to_owned(),
        ))
    } else if let Some((_, part)) = summary(&jobs) {
        let percent = format!("{:.0}%", part * 100.0);
        let count = maia_base::say::count(jobs.len(), "job", "jobs");
        let bar = rune::row()
            .w(36.0)
            .child(meter(&app.look, part, c.accent))
            .a11y_hidden();
        let words = if narrow {
            percent.clone()
        } else {
            format!("{count} · {percent}")
        };
        Some((bar, words, format!("{count}, {percent} done")))
    } else if problems > 0 {
        let words = maia_base::say::count(problems, "problem", "problems");
        Some((
            sign(&icons::TRIANGLE_ALERT, c.danger),
            words.clone(),
            format!("{words} with a job"),
        ))
    } else {
        None
    }
}

/// The chip that says how far all jobs are together, or that one has a question or had a problem.
/// Nothing while there is nothing to say. In a `narrow` place it says less.
pub fn chip(app: &App, narrow: bool) -> Option<El> {
    let look = &app.look;
    let c = &look.colors;
    let is_open = app.over.dialog.as_ref().is_some_and(|dialog| {
        let dialog: &dyn std::any::Any = dialog.as_ref();
        dialog.is::<Panel>()
    });
    let (sign, words, spoken) = state(app, narrow)?;
    let chip = rune::row()
        .key("transfers")
        .h(24.0)
        .px(9.0)
        .gap(7.0)
        .items_center()
        .radius(look.corner(12.0))
        .role("button")
        .expanded(is_open)
        .child(sign)
        .child(line(words, style::META, c.ink));
    let chip = look.told(chip, &format!("{spoken}. Show all jobs"), &[]);
    let ground = if is_open { c.press } else { c.field };
    Some(
        look.answers(chip, Some(ground))
            .on_press(|app: &mut App, _: &mut Tx| app.open_transfers()),
    )
}

/// The panel of all jobs.
#[derive(Default)]
struct Panel {
    /// The waiting job the keyboard is at.
    marked: Option<u64>,
    /// The waiting job being carried to another place, and before which it would go.
    moving: Option<Moving>,
    /// When a question was last answered here, by the clock of the window.
    answered: Option<f64>,
}

/// A waiting job on its way to another place in the line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moving {
    id: u64,
    /// How many places down it is by now, or up.
    by: isize,
}

/// The waiting jobs in the order they will go.
fn waiting(app: &App) -> Vec<&Running> {
    let line = app.engines.ops.waiting();
    let mut waiting: Vec<&Running> = app
        .jobs
        .running
        .iter()
        .filter(|it| matches!(it.job.progress().phase, Phase::Waiting(_)))
        .collect();
    let place = |id: u64| line.iter().position(|known| *known == id);
    waiting.sort_by_key(|it| place(it.job.id).unwrap_or(usize::MAX));
    waiting
}

/// Those at work, paused or asking.
fn working(app: &App) -> Vec<&Running> {
    let is_waiting = |it: &&Running| matches!(it.job.progress().phase, Phase::Waiting(_));
    app.jobs
        .running
        .iter()
        .filter(|it| !is_waiting(it))
        .collect()
}

impl Dialog for Panel {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let (wide, high) = cx.window_size();
        let working = working(app);
        let waiting = waiting(app);
        let all = self.all(app, &working, &waiting);
        let list = rune::col()
            .key(LIST)
            // The keys are for the list until one goes to a button.
            .focusable(true)
            .no_focus_ring()
            .autofocus()
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(all);
        let sheet = rune::col()
            .key("transfers/sheet")
            .pin(
                None,
                None,
                Some(style::GAP + 8.0),
                Some(style::GAP + style::FOOT + 4.0),
            )
            .w(WIDE.min(wide - 32.0))
            .max_h((high - style::BAR - style::FOOT - 24.0).max(120.0))
            .role("dialog")
            .label("Jobs")
            .modal_tx(true, |app: &mut App, _: &mut Tx| app.close_dialog())
            .child(Self::top(app, &working))
            .child(list)
            .children((!waiting.is_empty()).then(|| keys(look)));
        let sheet = look.float(sheet, style::SHEET).clip_soft(0.0);
        rune::el()
            .key("transfers/layer")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(sheet)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let line: Vec<u64> = waiting(app).iter().map(|it| it.job.id).collect();
        let all: Vec<u64> = working(app).iter().map(|it| it.job.id).collect();
        let all: Vec<u64> = all.into_iter().chain(line.iter().copied()).collect();
        let place = |ids: &[u64]| ids.iter().position(|id| Some(*id) == self.marked);
        let marked = place(&all).and_then(|at| app.job(*all.get(at)?)).cloned();
        let at_button = tx.focused().is_some_and(|key| !key.ends_with(LIST));
        match event.key {
            Key::Down | Key::Up if event.mods.alt => {
                let Some((at, job)) = place(&line).zip(marked) else {
                    return News::None;
                };
                let to = if event.key == Key::Down {
                    // Before the one after the next, or at the end.
                    (at + 1 < line.len()).then_some(at + 2)
                } else {
                    at.checked_sub(1)
                };
                if let Some(to) = to {
                    app.engines.ops.move_to(job.id, line.get(to).copied());
                }
            }
            Key::Down => {
                let last = all.len().saturating_sub(1);
                let to = place(&all).map_or(0, |at| (at + 1).min(last));
                self.marked = all.get(to).copied();
            }
            Key::Up => {
                let to = place(&all).unwrap_or(0).saturating_sub(1);
                self.marked = all.get(to).copied();
            }
            Key::Delete => match marked {
                Some(job) => job.cancel(),
                None => return News::None,
            },
            Key::Enter if !at_button => match marked {
                Some(job) => app.press_job(&job),
                None => return News::None,
            },
            Key::Text(ref text) if text == " " && !at_button => app.pause_all(),
            _ => return News::None,
        }
        News::Some
    }

    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        app.files.transfers.unseen = 0;
        News::None
    }
}

/// Pauses a job, or has it go on.
fn pause(job: &Job) {
    if job.is_paused() {
        job.resume();
    } else {
        job.pause();
    }
}

fn nothing(look: &Look) -> El {
    let c = &look.colors;
    rune::col()
        .w_full()
        .py(24.0)
        .gap(4.0)
        .items_center()
        .child(line("Nothing under way", style::SECTION, c.ink))
        .child(
            maia_ui::words(
                "Copies, moves and other jobs that take a while are listed here.",
                style::TEXT,
                c.quiet,
            )
            .align(rune::Align::Center),
        )
}

/// What the keys do with the jobs in line.
fn keys(look: &Look) -> El {
    let hints = rune::row().w_full().px(16.0).py(9.0).gap(14.0).children([
        hint(look, &["Alt", "↑↓"], "Move"),
        hint(look, &["Enter"], "Start Now"),
        hint(look, &["Delete"], "Cancel"),
    ]);
    rune::col().w_full().child(hairline(look)).child(hints)
}

/// The name of a part of the panel, with what can be done with all of it.
fn head(look: &Look, words: String, action: Option<El>) -> El {
    rune::row()
        .w_full()
        .h(30.0)
        .mt(8.0)
        .items_center()
        .child(
            line(words, style::HEAD, look.colors.quiet)
                .grow(1.0)
                .role("heading"),
        )
        .children(action)
}

impl Panel {
    /// The jobs at work, those that wait and those that are over.
    fn all(&self, app: &App, working: &[&Running], waiting: &[&Running]) -> El {
        let look = &app.look;
        let ended = &app.files.transfers.ended;
        let mut list = rune::col().w_full().px(16.0).pb(12.0).gap(4.0);
        if working.is_empty() && waiting.is_empty() && ended.is_empty() {
            list = list.child(nothing(look));
        }
        for (at, it) in working.iter().enumerate() {
            if at > 0 {
                list = list.child(hairline(look));
            }
            list = list.child(card::working(app, &it.job, self.marked == Some(it.job.id)));
        }
        if !waiting.is_empty() {
            let count = maia_base::say::number(waiting.len() as u64);
            list = list.child(head(look, format!("Waiting · {count}"), None));
            list = list.children(self.waiting(look, waiting));
        }
        if !ended.is_empty() {
            let clear = Button::new(look, "transfers/clear", "Clear")
                .kind(Kind::Plain)
                .on_press(|app: &mut App, _: &mut Tx| app.files.transfers = Transfers::default())
                .el();
            list = list.child(head(look, "Finished".into(), Some(clear)));
            list = list.children(ended.iter().map(|it| card::ended(look, it)));
        }
        list
    }

    fn top(app: &App, working: &[&Running]) -> El {
        let look = &app.look;
        let pause = (!working.is_empty()).then(|| {
            let all_paused = working.iter().all(|it| it.job.is_paused());
            let (icon, label) = if all_paused {
                (&icons::PLAY, "Resume All")
            } else {
                (&icons::PAUSE, "Pause All")
            };
            IconButton::new(look, "transfers/pause-all", icon, label)
                .keys(vec!["Space".into()])
                .on_press(|app: &mut App, _: &mut Tx| app.pause_all())
                .el()
        });
        let close = IconButton::new(look, "transfers/close", &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        rune::row()
            .w_full()
            .pl(16.0)
            .pr(10.0)
            .pt(10.0)
            .pb(4.0)
            .gap(2.0)
            .items_center()
            .child(
                line("Jobs", style::TITLE, look.colors.ink)
                    .grow(1.0)
                    .role("heading"),
            )
            .children(pause)
            .child(close)
    }

    /// The jobs in line, the carried one where it would go.
    fn waiting<'a>(
        &'a self,
        look: &'a Look,
        waiting: &'a [&'a Running],
    ) -> impl Iterator<Item = El> + 'a {
        let count = waiting.len();
        waiting.iter().enumerate().map(move |(at, it)| {
            let id = it.job.id;
            let moving = self.moving.filter(|moving| moving.id == id);
            card::waiting(
                look,
                &it.job,
                card::Place {
                    at,
                    of: count,
                    marked: self.marked == Some(id),
                    moving: moving.map(|moving| moving.by),
                },
            )
        })
    }
}

impl App {
    /// Opens the panel of all jobs.
    pub fn open_transfers(&mut self) {
        self.files.transfers.unseen = 0;
        self.show(Panel::default());
    }

    /// Pauses all jobs that are at work, or has them go on when all are paused.
    fn pause_all(&mut self) {
        let working = working(self);
        let all_paused = working.iter().all(|it| it.job.is_paused());
        for it in working {
            if all_paused {
                it.job.resume();
            } else {
                it.job.pause();
            }
        }
    }

    /// What Return does with the job the keyboard is at: one that waits begins, one that asks is
    /// answered, and any other pauses or goes on.
    fn press_job(&mut self, job: &Job) {
        match job.progress().phase {
            Phase::Waiting(_) => job.start_now(),
            Phase::Asking(clash) => self.ask_clash(job.id, clash),
            _ => pause(job),
        }
    }

    fn job(&self, id: u64) -> Option<&Job> {
        let mut running = self.jobs.running.iter();
        running.find(|it| it.job.id == id).map(|it| &it.job)
    }

    /// The waiting job `id` was carried `by` places and let go.
    fn job_carried(&mut self, id: u64, by: isize) {
        let ids: Vec<u64> = waiting(self).iter().map(|it| it.job.id).collect();
        let Some(at) = ids.iter().position(|known| *known == id) else {
            return;
        };
        let to = at.saturating_add_signed(by).min(ids.len() - 1);
        if to != at {
            // Before the one that is there now, or behind it on the way down.
            let before = if to > at { to + 1 } else { to };
            self.engines.ops.move_to(id, ids.get(before).copied());
        }
    }

    /// Does what failed of a job that is over once more.
    fn job_again(&mut self, id: u64) {
        let ended = &mut self.files.transfers.ended;
        let Some(at) = ended.iter().position(|it| it.id == id) else {
            return;
        };
        if let Some(task) = ended.remove(at).and_then(|it| it.again) {
            self.start(task, None);
        }
    }

    /// Where the chip is when the panel at the corner has no foot.
    pub fn loose_chip(&self, panels: &[(crate::panels::Id, Rect)]) -> Option<El> {
        let (id, _) = panels.last()?;
        self.panels.get(*id).filter(|it| it.tab().hides_list())?;
        let chip = chip(self, false)?;
        let place = rune::row()
            .pin(None, None, Some(style::GAP + 8.0), Some(style::GAP + 8.0))
            .padding(4.0)
            .child(chip);
        Some(self.look.float(place, style::MENU))
    }
}
