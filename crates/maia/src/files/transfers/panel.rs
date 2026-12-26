//! The panel of all jobs: those at work, those in line, and what became of the others.

use maia_ops::{Job, Phase};
use maia_ui::{Button, IconButton, Kind, Look, hairline, hint, icons, line, style};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx};

use super::{Transfers, WIDE, card};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::jobs::Running;

/// The key of the list in it.
const LIST: &str = "transfers/list";

/// The panel of all jobs.
#[derive(Default)]
pub struct Panel {
    /// The waiting job the keyboard is at.
    pub marked: Option<u64>,
    /// The waiting job being carried to another place, and before which it would go.
    pub moving: Option<Moving>,
    /// When a question was last answered here, by the clock of the window.
    pub answered: Option<f64>,
}

pub fn is_open(app: &App) -> bool {
    app.over.dialog.as_ref().is_some_and(|dialog| {
        let dialog: &dyn std::any::Any = dialog.as_ref();
        dialog.is::<Panel>()
    })
}

/// A waiting job on its way to another place in the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    pub id: u64,
    /// How many places down it is by now, or up.
    pub by: isize,
}

/// The waiting jobs in the order they will go.
pub fn waiting(app: &App) -> Vec<&Running> {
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
        let all: Vec<u64> = working(app)
            .iter()
            .chain(&waiting(app))
            .map(|it| it.job.id)
            .collect();
        let at = all.iter().position(|id| Some(*id) == self.marked);
        let marked = at.and_then(|at| app.job(*all.get(at)?)).cloned();
        let at_button = tx.focused().is_some_and(|key| !key.ends_with(LIST));
        match event.key {
            Key::Down | Key::Up if event.mods.alt => match marked {
                Some(job) => app.job_carried(job.id, if event.key == Key::Down { 1 } else { -1 }),
                None => return News::None,
            },
            Key::Down => {
                let last = all.len().saturating_sub(1);
                self.marked = all.get(at.map_or(0, |at| (at + 1).min(last))).copied();
            }
            Key::Up => self.marked = all.get(at.unwrap_or(0).saturating_sub(1)).copied(),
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
pub fn pause(job: &Job) {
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
    /// Opens it.
    pub fn open_transfers(&mut self) {
        self.files.transfers.unseen = 0;
        self.show(Panel::default());
    }

    /// Pauses all jobs that are at work, or has them go on when all are paused.
    fn pause_all(&mut self) {
        let working = working(self);
        let all_paused = working.iter().all(|it| it.job.is_paused());
        let others = working.iter().filter(|it| it.job.is_paused() == all_paused);
        others.for_each(|it| pause(&it.job));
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

    pub fn job(&self, id: u64) -> Option<&Job> {
        let mut running = self.jobs.running.iter();
        running.find(|it| it.job.id == id).map(|it| &it.job)
    }

    /// The waiting job `id` was carried `by` places and let go.
    pub fn job_carried(&mut self, id: u64, by: isize) {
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
    pub fn job_again(&mut self, id: u64) {
        let ended = &mut self.files.transfers.ended;
        let Some(at) = ended.iter().position(|it| it.id == id) else {
            return;
        };
        if let Some(task) = ended.remove(at).and_then(|it| it.again) {
            self.start(task, None);
        }
    }
}
