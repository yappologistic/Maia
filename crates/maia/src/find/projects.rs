//! Recent Projects: every repository in the home folder, and which have work that is nowhere
//! else. A project opens with the panels and tabs it was left with.

use std::path::{Path, PathBuf};

use maia_base::say;
use maia_config::session::Layout;
use maia_find::project;
use maia_find::projects::{Asked, Place, Project, Projects, Unsaved};
use maia_ui::{Finder, Look, Segments, TextField, icons, line, style};
use rune::{Color, Cx, El, Icon, Key, KeyEvent, Mods, TextEdit, Tx};

use super::rows::{self, hints, nothing, row, rows_seen, status, step};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::tab::Moment;

const LIST: &str = "projects/list";

pub(super) struct Recent {
    projects: Projects,
    typed: TextEdit,
    at: usize,
    unsaved: bool,
    /// No key or press has moved to a row: the first stays the one while projects come in.
    untouched: bool,
}

pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let around = &app.engines.around;
    let mut visits: Vec<_> = app.saved.visits.iter().collect();
    visits.sort_unstable_by_key(|(_, visit)| std::cmp::Reverse(visit.at));
    let place = Place {
        home: around.folders.home.clone(),
        cache: around.state.join("projects"),
        recent: visits.into_iter().map(|(path, _)| path.clone()).collect(),
    };
    let mut projects = Projects::start(place, app.git(), app.engines.bell.wake());
    projects.ask(text);
    app.show(Recent {
        projects,
        typed: TextEdit::new(text),
        at: 0,
        unsaved: false,
        untouched: true,
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Here, as it was left.
    Here,
    /// Its folder in a tab of its own.
    Apart,
    /// The same, without going there.
    Behind,
}

impl Recent {
    fn choose(&mut self, app: &mut App, at: usize, way: Way) -> News {
        let Some(root) = self.projects.row(at).map(|project| project.root.clone()) else {
            return News::Some;
        };
        match way {
            Way::Here => app.open_project(&root),
            Way::Apart | Way::Behind => {
                let id = app.panels.active();
                app.new_tab(id, Moment::new(root), way == Way::Apart);
            }
        }
        if way == Way::Behind {
            News::Some
        } else {
            News::Close
        }
    }

    fn only_unsaved(&mut self, only: bool, tx: &mut Tx) {
        self.unsaved = only;
        self.projects.only_unsaved(only);
        self.first(tx);
    }

    fn first(&mut self, tx: &mut Tx) {
        (self.at, self.untouched) = (0, true);
        rows::reveal(tx, LIST, 0);
    }

    fn told(&self) -> String {
        let checking = self.projects.checking();
        if self.unsaved && checking > 0 {
            return format!("Checking {}…", say::count(checking, "project", "projects"));
        }
        let count = self.projects.count();
        if !self.projects.is_done() && count == 0 {
            return String::new();
        }
        say::count(count, "project", "projects")
    }
}

impl Dialog for Recent {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.projects.count();
        let which = Segments::new(
            look,
            "projects/which",
            "Which projects",
            ["All", "Unsaved"],
            usize::from(self.unsaved),
        )
        .el(|app: &mut App, place, tx: &mut Tx| {
            app.in_dialog::<Self>(|recent, _| {
                recent.only_unsaved(place == 1, tx);
                News::Some
            });
        });
        let field = TextField::new(look, "projects/field", &self.typed, "Open a project")
            .hint("Open a project…")
            .icon(&icons::FOLDER_GIT_2)
            .bare()
            .large()
            .follows(rows::lead(LIST, count, self.at))
            .end([which])
            .el(
                |app: &mut App| app.field_in(|recent: &mut Self| &mut recent.typed),
                rows::on(|recent: &mut Self, _, tx| {
                    recent.projects.ask(&recent.typed.text);
                    recent.first(tx);
                    News::Some
                }),
                |_: &mut App, _: &mut Tx| {},
            );
        let list = if count == 0 {
            nothing(look, self.projects.empty_note())
        } else {
            rows_seen(
                app,
                LIST,
                count,
                |_, _| rows::TWO,
                one,
                |app, seen| {
                    app.in_dialog::<Self>(|recent, _| {
                        recent.projects.on_screen(seen);
                        News::None
                    });
                },
            )
        };
        let keys: [(&[&str], &str); 3] = [
            (&["Enter"], "Open"),
            (&["Ctrl", "Enter"], "New tab"),
            (&["Tab"], "All or unsaved"),
        ];
        Finder::new(look, "projects", "Recent Projects", field)
            .width(680.0)
            .body([list])
            .foot([status(look, self.told())])
            .foot(hints(look, rows::wide(cx), &keys))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let count = self.projects.count();
        if step(&mut self.at, count, event, self.typed.text.is_empty()) {
            self.untouched = false;
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if event.key == Key::Tab && !event.mods.cmd {
            self.only_unsaved(!self.unsaved, tx);
            return News::Some;
        }
        if !rows::is_return(event, tx) {
            return News::None;
        }
        let way = if event.mods.cmd {
            Way::Apart
        } else {
            Way::Here
        };
        self.choose(app, self.at, way)
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        let now = self
            .projects
            .row(self.at)
            .map(|project| project.root.clone());
        if !self.projects.poll() {
            return News::None;
        }
        // The row stays on its project while others come in before it.
        let count = self.projects.count();
        let same = |at: &usize| self.projects.row(*at).map(|project| &project.root) == now.as_ref();
        self.at = match (0..count).find(same) {
            Some(at) if !self.untouched => at,
            _ if self.untouched => 0,
            _ => self.at.min(count.saturating_sub(1)),
        };
        tx.instant();
        News::Some
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(recent) = app.dialog_ref::<Recent>() else {
        return rune::el();
    };
    let Some(project) = recent.projects.row(at) else {
        return rune::el();
    };
    let (look, here) = (&app.look, at == recent.at);
    let (ink, faint) = rows::inks(look, here);
    let folder = app.short(project.root.parent().unwrap_or(&project.root));
    let names = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(80.0)
        .child(rows::found(
            look,
            &project.name,
            &recent.typed.text,
            style::LABEL,
            ink,
        ))
        .child(line(folder.clone(), style::META, faint).truncate_middle());
    let said = match recent.projects.said(project) {
        Some(Asked::Said(unsaved)) => marks(look, unsaved, faint, here),
        _ => Vec::new(),
    };
    let kept = app.kept_workspace(&project.root).map(|layout| {
        let sign = rune::icon(&icons::COLUMNS_2, 14.0).color(faint);
        let row = rune::row().h(20.0).items_center().child(sign);
        look.told(row, &told_layout(layout), &[])
    });
    let branch = rune::row()
        .gap(4.0)
        .items_center()
        .child(rune::icon(&icons::GIT_BRANCH, 13.0).color(faint))
        .child(line(project.branch.clone(), style::META, faint).max_w(140.0));
    row(look, rows::TWO, here)
        .label(project_label(project, &folder, recent))
        .child(rune::icon(&icons::FOLDER_GIT_2, 18.0).color(faint))
        .child(names)
        .children(said)
        .children(kept)
        .child(branch)
        .on_press(rows::on(move |recent: &mut Recent, app, _| {
            recent.choose(app, at, Way::Here)
        }))
        .on_press_with(
            Mods::CTRL,
            rows::on(move |recent: &mut Recent, app, _| recent.choose(app, at, Way::Apart)),
        )
        .on_middle_press(rows::on(move |recent: &mut Recent, app, _| {
            recent.choose(app, at, Way::Behind)
        }))
}

/// What a row says to who hears it: its marks are pictures.
fn project_label(project: &Project, folder: &str, recent: &Recent) -> String {
    let mut label = format!("{}, in {folder}, on {}", project.name, project.branch);
    if let Some(Asked::Said(unsaved)) = recent.projects.said(project) {
        for (_, what) in told(unsaved) {
            label.push_str(", ");
            label.push_str(&what);
        }
    }
    label
}

/// Each mark of a project that has something: a short one for the row, and in words.
fn told(unsaved: Unsaved) -> Vec<(Mark, String)> {
    let count = |n: u32, one: &str, many: &str| say::count(n as usize, one, many);
    let mut marks = Vec::new();
    if unsaved.changed > 0 {
        let what = count(unsaved.changed, "changed file", "changed files");
        marks.push((Mark::Changed(unsaved.changed), what));
    }
    if unsaved.ahead > 0 {
        let what = count(unsaved.ahead, "commit", "commits");
        marks.push((Mark::Ahead(unsaved.ahead), format!("{what} not pushed")));
    }
    if unsaved.behind > 0 {
        let what = count(unsaved.behind, "commit", "commits");
        marks.push((Mark::Behind(unsaved.behind), format!("{what} to pull")));
    }
    if unsaved.stashes > 0 {
        let what = count(unsaved.stashes, "stash", "stashes");
        marks.push((Mark::Stashed(unsaved.stashes), what));
    }
    marks
}

enum Mark {
    Changed(u32),
    Ahead(u32),
    Behind(u32),
    Stashed(u32),
}

fn marks(look: &Look, unsaved: Unsaved, faint: Color, here: bool) -> Vec<El> {
    let c = &look.colors;
    let tint = |color: Color| if here { faint } else { color };
    let with = |icon: &'static Icon, n: u32, color: Color| {
        rune::row()
            .gap(2.0)
            .items_center()
            .child(rune::icon(icon, 12.0).color(color))
            .child(
                rune::text(n.to_string())
                    .font(style::META)
                    .color(color)
                    .nowrap(),
            )
    };
    let marks = told(unsaved).into_iter().map(|(mark, what)| {
        let mark = match mark {
            Mark::Changed(n) => with(&icons::PENCIL, n, tint(c.warn)),
            Mark::Ahead(n) => with(&icons::ARROW_UP, n, tint(c.accent_text)),
            Mark::Behind(n) => with(&icons::ARROW_DOWN, n, faint),
            Mark::Stashed(n) => with(&icons::LAYERS, n, faint),
        };
        look.told(mark.h(20.0), &what, &[])
    });
    marks.collect()
}

/// "Opens as you left it: 3 tabs in 2 panels".
fn told_layout(layout: &Layout) -> String {
    let tabs = layout.panels.iter().map(|panel| panel.tabs.len()).sum();
    let tabs = say::count(tabs, "tab", "tabs");
    let panels = say::count(layout.panels.len(), "panel", "panels");
    format!("Opens as you left it: {tabs} in {panels}")
}

impl App {
    /// The panels and tabs `root` was left with, as long as one of them is still in it: a project
    /// that was moved starts fresh.
    fn kept_workspace(&self, root: &Path) -> Option<&Layout> {
        let layout = self.saved.workspaces.get(root)?;
        let mut tabs = layout.panels.iter().flat_map(|panel| &panel.tabs);
        tabs.any(|tab| tab.path.starts_with(root)).then_some(layout)
    }

    /// Opens the project at `root` as it was left, or its folder in the tab in front. What is
    /// open now is kept for the project it is about.
    fn open_project(&mut self, root: &Path) {
        let kept = self.kept_workspace(root).cloned();
        self.keep_workspace();
        if !kept.is_some_and(|layout| self.wear_layout(&layout)) {
            let id = self.panels.active();
            self.go(id, Moment::new(root.to_path_buf()));
        }
    }

    /// Remembers the panels and tabs for the project the tab in front is in.
    pub(crate) fn keep_workspace(&mut self) {
        let tab = self.tab();
        if !tab.is_real() {
            return;
        }
        let home = &self.engines.around.folders.home;
        let root: Option<PathBuf> = project::git_root(&tab.path, home);
        let (Some(root), Some(layout)) = (root, self.layout()) else {
            return;
        };
        self.saved.workspaces.insert(root, layout);
        self.keep_saved();
    }
}
