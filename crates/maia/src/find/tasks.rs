//! Run Task: what the project's manifests can be told to do, run in a terminal that stays open.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use maia_base::say;
use maia_find::tasks::{self, Group, Task};
use maia_fs::fuzzy::Needle;
use maia_ui::{icons, line, style};
use rune::{El, Icon, Tx};

use super::rows;
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, How, Row, Shown};

const NONE: &str = "No tasks here: no package.json, Cargo.toml, Makefile, justfile, \
                    pyproject.toml or other manifest that has them.";

pub(super) struct Tasks {
    folder: PathBuf,
    /// `None` until the manifests are read.
    groups: Option<Vec<Group>>,
    reading: Receiver<Vec<Group>>,
    text: String,
    lines: Vec<Line>,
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
    let tasks = Tasks {
        folder,
        groups: None,
        reading,
        text: String::new(),
        lines: Vec::new(),
    };
    let finder = Finder::with(tasks, text, app);
    app.show(finder);
}

impl Tasks {
    /// The manifest of a row.
    fn group(&self, at: usize) -> Option<&Group> {
        let (Line::Head(group) | Line::Task(group, _)) = self.lines.get(at)?;
        self.groups.as_ref()?.get(*group)
    }

    fn task(&self, at: usize) -> Option<(&Group, &Task)> {
        let Some(Line::Task(_, task)) = self.lines.get(at) else {
            return None;
        };
        let group = self.group(at)?;
        Some((group, group.tasks.get(*task)?))
    }

    /// Lists the tasks whose name or command fits what is typed, best first in each manifest.
    fn lay(&mut self) {
        let needle = Needle::new(&self.text);
        let typed = self.text.to_lowercase();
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
}

impl Finds for Tasks {
    const KEY: &'static str = "tasks";

    fn label(&self) -> String {
        "Run a task".into()
    }

    fn hint(&self, _: &App) -> String {
        "Run a task…".into()
    }

    fn icon(&self) -> &'static Icon {
        &icons::PLAY
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn is_row(&self, at: usize) -> bool {
        matches!(self.lines.get(at), Some(Line::Task(..)))
    }

    fn id(&self, at: usize) -> String {
        match self.lines.get(at) {
            Some(Line::Head(group)) => format!("{group}"),
            Some(Line::Task(group, task)) => format!("{group}/{task}"),
            None => String::new(),
        }
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown { typed, inks, .. } = shown;
        if let Some((_, task)) = self.task(at) {
            let parts = vec![
                rune::icon(&icons::PLAY, 14.0).color(inks.more),
                rows::found(&task.name, typed, style::LABEL, inks).max_w(260.0),
                line(task.detail.clone(), style::CODE, inks.more).shrink(),
            ];
            return Row::new(format!("{}, {}", task.name, task.detail), parts);
        }
        let Some(group) = self.group(at) else {
            return Row::new("", Vec::new());
        };
        let Row {
            label, mut parts, ..
        } = finder::heading(app, &group.source, group.tasks.len());
        // The folder is said only where it is not the one that is open.
        if group.folder != self.folder {
            let folder = app.short(&group.folder);
            parts.push(
                line(folder, style::META, inks.more)
                    .truncate_middle()
                    .pt(8.0),
            );
        }
        Row::new(label, parts)
    }

    fn typed(&mut self, _: &mut App, text: &str) {
        text.trim().clone_into(&mut self.text);
        self.lay();
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, _: &mut Tx) -> News {
        self.run(app, at)
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        let Ok(groups) = self.reading.try_recv() else {
            return News::None;
        };
        self.groups = Some(groups);
        self.lay();
        News::Some
    }

    fn waits(&self) -> bool {
        self.groups.is_none()
    }

    fn nothing(&self, app: &App) -> El {
        let words = match &self.groups {
            None => "Reading the project…",
            Some(groups) if groups.is_empty() => NONE,
            Some(_) => "No task by that name",
        };
        finder::nothing(app, words)
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![("Enter", "Run in a terminal")]
    }

    fn about(&self, app: &App, _: Option<usize>) -> (String, bool) {
        let words = self.groups.as_ref().map(|_| {
            let tasks = (0..self.lines.len()).filter(|at| self.is_row(*at)).count();
            let tasks = say::count(tasks, "task", "tasks");
            format!("{tasks} · {}", app.short(&self.folder))
        });
        (words.unwrap_or_default(), false)
    }
}
