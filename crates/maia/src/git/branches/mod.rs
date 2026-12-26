//! The sheet of branches: what HEAD is on and how far it is from its remote, and everything that
//! can be switched to, brought back or opened from there.

mod draw;
mod menu;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::say;
use maia_config::Command;
use maia_git::Repository;
use maia_git::act::Op;
use maia_git::branches::{Branch, Branches, branches};
use maia_ui::{Button, Dialog as Sheet, icons};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx};

use super::foot::apart_in_words;
use super::naming::Named;
use crate::app::App;
use crate::dialog::{self, Dialog, News};
use crate::tab::Moment;

const FILTER: &str = "branches/filter";
const LIST: &str = "branches/list";
/// Lines the keyboard goes by with a page.
const PAGE: usize = 8;
const HIGH: f32 = 32.0;
/// In a window lower than this the buttons scroll with the branches.
const LOW: f32 = 440.0;

/// What a line of the list is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Head(&'static str),
    /// A local branch, by its place.
    Local(usize),
    Remote(usize),
    Stash(usize),
    Tree(usize),
    /// A branch that is not there yet, with what was typed for its name.
    New(String),
}

/// The sheet.
pub struct BranchSheet {
    repository: Repository,
    known: Option<Result<Branches, String>>,
    reading: Option<Receiver<Result<Branches, String>>>,
    filter: TextEdit,
    lines: Vec<Line>,
    /// The line the keyboard is at.
    at: usize,
    /// The branch that it asks about.
    deletes: Option<menu::Deletes>,
}

impl BranchSheet {
    fn read(&mut self, app: &App) {
        let repository = self.repository.clone();
        self.reading = Some(
            app.engines
                .errand(move || branches(&repository).map_err(|why| say::error(&why))),
        );
    }

    fn found(&self) -> Option<&Branches> {
        self.known.as_ref()?.as_ref().ok()
    }

    fn current(&self) -> Option<&Branch> {
        self.found()?.local.iter().find(|branch| branch.is_current)
    }

    /// Lists what has the letters that are typed, the current branch first.
    fn lay(&mut self) {
        let Some(Ok(found)) = &self.known else { return };
        let typed = self.filter.text.trim().to_lowercase();
        let fits = |name: &str| typed.is_empty() || name.to_lowercase().contains(&typed);
        let mut lines = Vec::new();
        let mut section = |head: &'static str, places: Vec<Line>| {
            if !places.is_empty() {
                lines.push(Line::Head(head));
                lines.extend(places);
            }
        };
        let mut local: Vec<usize> = (0..found.local.len()).collect();
        local.retain(|&at| found.local.get(at).is_some_and(|it| fits(&it.name)));
        local.sort_by_key(|&at| !found.local.get(at).is_some_and(|it| it.is_current));
        section("Branches", local.into_iter().map(Line::Local).collect());
        let places = |fit: &dyn Fn(usize) -> bool, many: usize, line: fn(usize) -> Line| {
            (0..many).filter(|&at| fit(at)).map(line).collect()
        };
        let remote = |at: usize| found.remote.get(at).is_some_and(|name| fits(name));
        section(
            "On remotes",
            places(&remote, found.remote.len(), Line::Remote),
        );
        let stash = |at: usize| found.stashes.get(at).is_some_and(|it| fits(&it.subject));
        section("Stashes", places(&stash, found.stashes.len(), Line::Stash));
        let tree = |at: usize| {
            let tree = found.work_trees.get(at);
            tree.is_some_and(|it| fits(&it.branch) || fits(&it.path.to_string_lossy()))
        };
        section(
            "Work trees",
            places(&tree, found.work_trees.len(), Line::Tree),
        );
        let name = self.filter.text.trim();
        let is_there = found.local.iter().any(|branch| branch.name == name);
        if !name.is_empty() && !is_there {
            lines.push(Line::New(name.to_owned()));
        }
        self.lines = lines;
        let live = |line: &Line| !matches!(line, Line::Head(_));
        if !self.lines.get(self.at).is_some_and(live) {
            self.at = self.lines.iter().position(live).unwrap_or(0);
        }
    }

    /// Moves the keyboard by `lines`, past the headings.
    fn step(&mut self, lines: isize, tx: &mut Tx) {
        let live: Vec<usize> = (0..self.lines.len())
            .filter(|&at| !matches!(self.lines.get(at), Some(Line::Head(_))))
            .collect();
        let now = live.iter().position(|&at| at == self.at).unwrap_or(0);
        let to = now
            .saturating_add_signed(lines)
            .min(live.len().saturating_sub(1));
        if let Some(&at) = live.get(to) {
            self.at = at;
            // The first line shows its heading too.
            let shown = if to == 0 { 0 } else { at };
            tx.scroll_into_view_in(LIST, row_key(shown));
        }
    }

    fn chosen_branch(&self) -> Option<&Branch> {
        match self.lines.get(self.at)? {
            Line::Local(at) => self.found()?.local.get(*at),
            _ => None,
        }
    }

    /// Where a tab goes for the line `at`, or the change that a press on it makes.
    fn deed(&self, at: usize) -> Option<Deed> {
        let found = self.found()?;
        Some(match self.lines.get(at)? {
            Line::Head(_) => return None,
            Line::Local(at) => {
                let branch = found.local.get(*at)?;
                if branch.is_current {
                    return None;
                }
                let title = format!("Couldn't switch to {}", branch.name);
                Deed::Change(Op::Switch(branch.name.clone()), title)
            }
            Line::Remote(at) => {
                let name = found.remote.get(*at)?.clone();
                let title = format!("Couldn't check out {name}");
                Deed::Change(Op::Track(name), title)
            }
            Line::Stash(_) => Deed::Menu,
            Line::Tree(at) => Deed::Open(found.work_trees.get(*at)?.path.clone()),
            Line::New(name) => {
                let title = format!("Couldn't create {name}");
                Deed::Change(Op::Create(name.clone()), title)
            }
        })
    }
}

/// What a press on a line comes to.
enum Deed {
    Change(Op, String),
    Open(PathBuf),
    Menu,
}

fn row_key(at: usize) -> String {
    format!("branches/{at}")
}

impl Dialog for BranchSheet {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let is_low = cx.window_size().1 < LOW;
        let look = &app.look;
        let about = match self.current() {
            Some(branch) => {
                let follows = match branch.upstream.as_str() {
                    "" => format!("On {}, which is not published", branch.name),
                    upstream => format!("On {}, which follows {upstream}", branch.name),
                };
                match apart_in_words(branch.ahead, branch.behind).as_str() {
                    "" => follows,
                    apart => format!("{follows}. {}", capital(apart)),
                }
            }
            None if self.found().is_some() => "On no branch".to_owned(),
            None => String::new(),
        };
        let to = |key: &str, name: &str, icon, command| {
            Button::new(look, format!("branches/{key}"), name)
                .icon(icon)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.close_dialog();
                    app.run(command, tx);
                })
                .el()
        };
        let list = self.list(app);
        let (body, foot) = if is_low {
            // All of it moves, or no branch would be in sight.
            let all = scrolled().child(self.top(app)).child(list);
            (vec![all], Vec::new())
        } else {
            let foot = vec![
                to("history", "History", &icons::HISTORY, Command::GitHistory),
                to(
                    "changes",
                    "Changes",
                    &icons::GIT_COMMIT_HORIZONTAL,
                    Command::GitChanges,
                ),
            ];
            // What stands for a list is in the middle, and does not move.
            let has_list = self.found().is_some();
            let list = if has_list {
                scrolled().child(list)
            } else {
                list
            };
            (vec![self.top(app), list], foot)
        };
        let foot = self.question(look).unwrap_or(foot);
        Sheet::new(look, "branches", "Branches")
            .icon(&icons::GIT_BRANCH)
            .about(about)
            .width(520.0)
            .height(560.0)
            .flush()
            .body(body)
            .foot(foot)
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let is_menu =
            event.key == Key::ContextMenu || event.key == Key::Function(10) && event.mods.shift;
        if let Some(deletes) = &self.deletes {
            match event.key {
                Key::Escape => self.deletes = None,
                Key::Enter if !deletes.ask.is_unread(tx) => self.delete(app),
                Key::Enter | Key::Delete => {}
                _ => return News::None,
            }
            return News::Some;
        }
        match event.key {
            Key::Down => self.step(1, tx),
            Key::Up => self.step(-1, tx),
            Key::PageDown => self.step(PAGE as isize, tx),
            Key::PageUp => self.step(-(PAGE as isize), tx),
            Key::Function(2) => {
                let Some(name) = self.chosen_branch().map(|it| it.name.clone()) else {
                    return News::None;
                };
                app.ask_name(&self.repository, Named::Branch(name), tx);
                return News::Close;
            }
            // In the field it takes letters away, as long as there are some.
            Key::Delete if self.filter.text.is_empty() => {
                let branch = self.chosen_branch().filter(|branch| !branch.is_current);
                let Some(name) = branch.map(|branch| branch.name.clone()) else {
                    return News::None;
                };
                self.ask_delete(&name, tx.clock());
            }
            _ if is_menu => self.line_menu(app, self.at, None, tx),
            _ => return News::None,
        }
        News::Some
    }

    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        let Some(reading) = &self.reading else {
            return News::None;
        };
        match reading.try_recv() {
            Ok(known) => {
                self.known = Some(known);
                self.reading = None;
                self.lay();
                News::Some
            }
            Err(TryRecvError::Empty) => News::None,
            Err(TryRecvError::Disconnected) => {
                self.read(app);
                News::None
            }
        }
    }
}

fn scrolled() -> El {
    rune::col()
        .key(LIST)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(8.0)
        .scroll(ScrollSpec::default())
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

impl App {
    /// Opens the sheet of branches.
    pub(crate) fn branch_menu(&mut self, tx: &mut Tx) {
        self.open_branches();
        tx.focus_when_shown(FILTER, false);
    }

    /// Opens the sheet, without the keyboard in its field yet.
    pub(super) fn open_branches(&mut self) {
        let Some(status) = self.tab().status() else {
            return self.not_in_a_repository();
        };
        let mut sheet = BranchSheet {
            repository: status.repository().clone(),
            known: None,
            reading: None,
            filter: TextEdit::default(),
            lines: Vec::new(),
            at: 0,
            deletes: None,
        };
        sheet.read(self);
        self.show(sheet);
    }

    /// What the sheet of branches shows may be old by now.
    pub(super) fn reread_branches(&mut self) {
        let Some(sheet) = self.dialog_as::<BranchSheet>() else {
            return;
        };
        let repository = sheet.repository.clone();
        let reading = self
            .engines
            .errand(move || branches(&repository).map_err(|why| say::error(&why)));
        if let Some(sheet) = self.dialog_as::<BranchSheet>() {
            sheet.reading = Some(reading);
        }
    }

    /// Has a change made in the repository that the sheet of branches is about.
    fn change_here(&mut self, op: Op, title: &str) {
        if let Some(sheet) = self.dialog_as::<BranchSheet>() {
            let repository = sheet.repository.clone();
            self.change_repository(&repository, op, title);
        }
    }

    fn new_branch_here(&mut self, tx: &mut Tx) {
        let Some(sheet) = self.dialog_as::<BranchSheet>() else {
            return;
        };
        let from = sheet.current().map(|branch| branch.name.clone());
        let repository = sheet.repository.clone();
        let from = from.unwrap_or_else(|| "HEAD".into());
        self.ask_name(&repository, Named::BranchHere { from }, tx);
    }

    fn branch_line_pressed(&mut self, at: usize, tx: &mut Tx) {
        let Some(sheet) = self.dialog_as::<BranchSheet>() else {
            return;
        };
        // It asks something: a key that is held down is no answer to it.
        if sheet.deletes.is_some() {
            return;
        }
        sheet.at = at;
        let repository = sheet.repository.clone();
        match sheet.deed(at) {
            None => {}
            Some(Deed::Menu) => self.branch_line_menu(at, tx),
            Some(Deed::Open(path)) => {
                self.close_dialog();
                let panel = self.panels.active();
                self.new_tab(panel, Moment::new(path), true);
            }
            Some(Deed::Change(op, title)) => {
                self.close_dialog();
                self.change_repository(&repository, op, title);
            }
        }
    }

    fn branch_line_menu(&mut self, at: usize, tx: &mut Tx) {
        // The sheet is lent to itself, since opening a menu changes the window.
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        if let Some(sheet) = dialog::seen::<BranchSheet>(dialog.as_ref()) {
            sheet.line_menu(self, at, None, tx);
        }
        self.dialog = Some(dialog);
        if let Some(sheet) = self.dialog_as::<BranchSheet>() {
            sheet.at = at;
        }
    }
}
