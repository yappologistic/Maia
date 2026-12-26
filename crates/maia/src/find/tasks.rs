//! Run Task: what the project's manifests can be told to do, run in a terminal that stays open.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use maia_base::say;
use maia_find::tasks::{self, Group, Task};
use maia_fs::fuzzy::Needle;
use maia_ui::{Finder, TextField, icons, line, style};
use rune::{Cx, El, KeyEvent, TextEdit, Tx};

use super::rows::{self, ONE, hints, nothing, row, rows, status, step};
use crate::app::App;
use crate::dialog::{Dialog, News};

const LIST: &str = "tasks/list";
const HEAD: f32 = 30.0;
const NONE: &str = "No tasks here: no package.json, Cargo.toml, Makefile, justfile, \
                    pyproject.toml or other manifest that has them.";

pub(super) struct Tasks {
    folder: PathBuf,
    /// `None` until the manifests are read.
    groups: Option<Vec<Group>>,
    reading: Receiver<Vec<Group>>,
    typed: TextEdit,
    lines: Vec<Line>,
    at: usize,
}

#[derive(Clone, Copy)]
enum Line {
    /// The manifest of the group at this place.
    Head(usize),
    /// A task of it.
    Task(usize, usize),
}

pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let folder = app.tab().path.clone();
    let (start, home) = (folder.clone(), app.engines.around.folders.home.clone());
    let reading = app.engines.errand(move || tasks::detect(&start, &home));
    app.show(Tasks {
        folder,
        groups: None,
        reading,
        typed: TextEdit::new(text),
        lines: Vec::new(),
        at: 0,
    });
}

impl Tasks {
    fn task(&self, at: usize) -> Option<(&Group, &Task)> {
        let Some(Line::Task(group, task)) = self.lines.get(at) else {
            return None;
        };
        let group = self.groups.as_ref()?.get(*group)?;
        Some((group, group.tasks.get(*task)?))
    }

    /// Lists the tasks whose name or command fits what is typed, best first in each manifest.
    fn lay(&mut self) {
        let needle = Needle::new(self.typed.text.trim());
        self.lines.clear();
        for (place, group) in self.groups.iter().flatten().enumerate() {
            let mut fits: Vec<(i32, usize)> = Vec::new();
            for (at, task) in group.tasks.iter().enumerate() {
                let score = if needle.is_empty() {
                    Some(0)
                } else {
                    let name = needle.places(&task.name).map(|(score, _)| score);
                    // A word of the command helps to find it, after every name that fits.
                    let detail = || {
                        let detail = task.detail.to_lowercase();
                        let typed = self.typed.text.trim().to_lowercase();
                        detail.contains(&typed).then_some(i32::MIN)
                    };
                    name.or_else(detail)
                };
                fits.extend(score.map(|score| (score, at)));
            }
            fits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            if !fits.is_empty() {
                self.lines.push(Line::Head(place));
                let tasks = fits.into_iter().map(|(_, at)| Line::Task(place, at));
                self.lines.extend(tasks);
            }
        }
        self.at = usize::from(!self.lines.is_empty());
    }

    fn run(&mut self, app: &mut App, at: usize) -> News {
        let Some((group, task)) = self.task(at) else {
            return News::Some;
        };
        let launcher = Arc::clone(&app.engines.launcher);
        let (folder, name) = (group.folder.clone(), task.command.join(" "));
        let command: Vec<OsString> = task.command.iter().map(OsString::from).collect();
        app.launching.push(app.engines.errand(move || {
            let started = launcher.run_in_terminal(&folder, &command);
            started
                .err()
                .map(|why| format!("Couldn't start a terminal: {why}"))
        }));
        app.notices.say(format!("Running {name} in a terminal"));
        News::Close
    }

    fn told(&self, app: &App) -> String {
        let count = self
            .lines
            .iter()
            .filter(|line| matches!(line, Line::Task(..)));
        match &self.groups {
            None => String::new(),
            Some(_) => format!(
                "{} · {}",
                say::count(count.count(), "task", "tasks"),
                app.short(&self.folder)
            ),
        }
    }
}

impl Dialog for Tasks {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.lines.len();
        let field = TextField::new(look, "tasks/field", &self.typed, "Run a task")
            .hint("Run a task…")
            .icon(&icons::PLAY)
            .bare()
            .large()
            .follows(rows::lead(LIST, count, self.at))
            .el(
                |app: &mut App| app.field_in(|tasks: &mut Self| &mut tasks.typed),
                rows::on(|tasks: &mut Self, _, tx| {
                    tasks.lay();
                    rows::reveal(tx, LIST, 0);
                    News::Some
                }),
                |_: &mut App, _: &mut Tx| {},
            );
        let list = match &self.groups {
            None => nothing(look, "Reading the project…"),
            Some(groups) if groups.is_empty() => {
                rune::row().w_full().px(24.0).py(28.0).center().child(
                    maia_ui::words(NONE, style::TEXT, look.colors.quiet)
                        .max_w(440.0)
                        .align(rune::Align::Center),
                )
            }
            Some(_) if count == 0 => nothing(look, "No task by that name"),
            Some(_) => rows(LIST, count, high, one),
        };
        Finder::new(look, "tasks", "Run Task", field)
            .height(52.0 + 37.0 + rows::high(12, ONE))
            .body([list])
            .foot([status(look, self.told(app))])
            .foot(hints(
                look,
                rows::wide(cx),
                &[(&["Enter"], "Run in a terminal")],
            ))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let count = self.lines.len();
        if step(&mut self.at, count, event, self.typed.text.is_empty()) {
            if matches!(self.lines.get(self.at), Some(Line::Head(_))) {
                // Headings are passed over. The first line is always one.
                self.at = match event.key {
                    rune::Key::Up | rune::Key::PageUp if self.at > 0 => self.at - 1,
                    rune::Key::Up => count - 1,
                    _ => self.at + 1,
                };
            }
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if rows::is_return(event, tx) {
            return self.run(app, self.at);
        }
        News::None
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        let Ok(groups) = self.reading.try_recv() else {
            return News::None;
        };
        self.groups = Some(groups);
        self.lay();
        tx.instant();
        News::Some
    }
}

fn high(app: &App, at: usize) -> f32 {
    let tasks = app.dialog_ref::<Tasks>();
    match tasks.and_then(|tasks| tasks.lines.get(at)) {
        Some(Line::Head(_)) => HEAD,
        _ => ONE,
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(tasks) = app.dialog_ref::<Tasks>() else {
        return rune::el();
    };
    let look = &app.look;
    let c = &look.colors;
    if let Some(Line::Head(group)) = tasks.lines.get(at) {
        let group = tasks.groups.as_ref().and_then(|groups| groups.get(*group));
        let Some(group) = group else {
            return rune::el();
        };
        // The folder is said only where it is not the one that is open.
        let place = (group.folder != tasks.folder)
            .then(|| line(app.short(&group.folder), style::META, c.quiet).truncate_middle());
        return rune::row()
            .h(HEAD)
            .px(10.0)
            .pb(5.0)
            .gap(8.0)
            .items_end()
            .child(line(group.source.clone(), style::HEAD, c.quiet).role("heading"))
            .children(place);
    }
    let Some((_, task)) = tasks.task(at) else {
        return rune::el();
    };
    let here = at == tasks.at;
    let (ink, faint) = rows::inks(look, here);
    row(look, ONE, here)
        .child(rune::icon(&icons::PLAY, 14.0).color(faint))
        .child(rows::found(look, &task.name, &tasks.typed.text, style::LABEL, ink).max_w(260.0))
        .child(
            line(task.detail.clone(), style::CODE, faint)
                .shrink()
                .min_w(0.0),
        )
        .on_press(rows::on(move |tasks: &mut Tasks, app, _| {
            tasks.run(app, at)
        }))
}
