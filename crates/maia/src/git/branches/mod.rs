//! The menu of branches: everything that can be switched to, brought back or opened from where HEAD
//! is, and what the remote is asked for. It hangs from the name of the branch.

mod draw;
mod menu;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::say;
use maia_git::Repository;
use maia_git::act::Op;
use maia_git::branches::{Branch, Branches, branches};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use super::naming::Named;
use super::page::page_of;
use super::{foot, page};
use crate::app::App;
use crate::dialog::{self, Dialog, News};
use crate::keys;
use crate::tab::Moment;

const FILTER: &str = "branches/filter";
const LIST: &str = "branches/list";
/// Lines the keyboard goes by with a page.
const PAGE: usize = 8;

/// What a line of the list is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Head(&'static str),
    /// A local branch, by its place.
    Local(usize),
    Remote(usize),
    Stash(usize),
    Tree(usize),
    /// A branch that is not there yet, with what was typed for its name, if anything.
    New(String),
}

/// The menu.
pub struct BranchMenu {
    repository: Repository,
    /// The key of what it hangs from.
    hook: String,
    known: Option<Result<Branches, String>>,
    reading: Option<Receiver<Result<Branches, String>>>,
    filter: TextEdit,
    lines: Vec<Line>,
    /// The line the keyboard is at.
    at: usize,
    /// The branch that it asks about.
    deletes: Option<menu::Deletes>,
}

impl BranchMenu {
    fn read(&mut self, app: &App) {
        let repository = self.repository.clone();
        self.reading = Some(
            app.engines
                .errand(move || branches(&repository).map_err(|why| say::error(&why))),
        );
    }

    /// Takes in what was read. The keyboard stays at its line, wherever that is now.
    fn take(&mut self, known: Result<Branches, String>) {
        let was = self.name_at(self.at);
        self.known = Some(known);
        self.lay();
        let mut places = 0..self.lines.len();
        if let Some(at) = places.find(|&at| was.is_some() && self.name_at(at) == was) {
            self.at = at;
        }
    }

    /// What tells the thing in a line from every other.
    fn name_at(&self, at: usize) -> Option<(&'static str, String)> {
        let found = self.found()?;
        Some(match self.lines.get(at)? {
            Line::Head(_) => return None,
            Line::New(name) => ("new", name.clone()),
            Line::Local(at) => ("local", found.local.get(*at)?.name.clone()),
            Line::Remote(at) => ("remote", found.remote.get(*at)?.clone()),
            Line::Stash(at) => ("stash", found.stashes.get(*at)?.hash.clone()),
            Line::Tree(at) => (
                "tree",
                found.work_trees.get(*at)?.path.display().to_string(),
            ),
        })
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
        let name = self.filter.text.trim();
        let is_there = found.local.iter().any(|branch| branch.name == name);
        let mut local: Vec<Line> = local.into_iter().map(Line::Local).collect();
        if name.is_empty() {
            local.push(Line::New(String::new()));
        }
        section("Branches", local);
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
        if !name.is_empty() && !is_there {
            lines.push(Line::New(name.to_owned()));
        }
        self.lines = lines;
        let live = |line: &Line| !matches!(line, Line::Head(_));
        if !self.lines.get(self.at).is_some_and(live) {
            self.at = self.lines.iter().position(live).unwrap_or(0);
        }
    }

    /// The filter says something else.
    fn typed(&mut self) {
        self.at = 0;
        self.lay();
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
            Line::New(name) if name.is_empty() => Deed::Ask,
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
    /// The name of a new branch is asked for.
    Ask,
}

fn row_key(at: usize) -> String {
    format!("branches/{at}")
}

impl Dialog for BranchMenu {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        self.draw(app, cx)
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
        match &event.key {
            Key::Escape if !self.filter.text.is_empty() => {
                self.filter = TextEdit::default();
                self.typed();
            }
            // Typed before the field was there.
            Key::Text(typed) if !tx.text_focused() && keys::types(event.mods) => {
                self.filter.insert(typed);
                self.typed();
            }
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

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.reading.is_some()
    }

    fn poll(&mut self, app: &mut App, _: &mut Tx) -> News {
        let Some(reading) = &self.reading else {
            return News::None;
        };
        match reading.try_recv() {
            Ok(known) => {
                self.reading = None;
                if let Ok(found) = &known {
                    let root = self.repository.root().to_owned();
                    app.git.branches = Some((root, found.clone()));
                }
                self.take(known);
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

impl App {
    /// Opens the menu of branches under what has the key `hook`, or under the branch that is on
    /// screen.
    pub(crate) fn branch_menu(&mut self, hook: Option<String>, tx: &mut Tx) {
        self.open_branches(hook);
        tx.focus_when_shown(FILTER, false);
    }

    /// Opens the menu, without the keyboard in its field yet.
    pub(super) fn open_branches(&mut self, hook: Option<String>) {
        let Some(status) = self.tab().status() else {
            return self.not_in_a_repository();
        };
        let mut menu = BranchMenu {
            repository: status.repository().clone(),
            hook: hook.unwrap_or_else(|| self.branch_on_screen()),
            known: None,
            reading: None,
            filter: TextEdit::default(),
            lines: Vec::new(),
            at: 0,
            deletes: None,
        };
        // What was there last is shown at once. After a switch it would be plainly wrong.
        if let Some((root, last)) = &self.git.branches
            && root == status.root()
            && last
                .local
                .iter()
                .any(|it| it.is_current && it.name == status.branch())
        {
            menu.take(Ok(last.clone()));
        }
        menu.read(self);
        self.show(menu);
    }

    /// The key of the branch's name in the panel in front, or of what stands above it all.
    fn branch_on_screen(&self) -> String {
        let id = self.panels.active();
        let has_foot = self.panels.get(id).is_some_and(foot::has_branch);
        if page_of(self, id).is_some() {
            page::branch_key(id)
        } else if has_foot {
            foot::branch_key(id)
        } else {
            format!("strip/{id}")
        }
    }

    /// What the menu of branches shows may be old by now.
    pub(super) fn reread_branches(&mut self) {
        let Some(menu) = self.dialog_as::<BranchMenu>() else {
            return;
        };
        let repository = menu.repository.clone();
        let reading = self
            .engines
            .errand(move || branches(&repository).map_err(|why| say::error(&why)));
        if let Some(menu) = self.dialog_as::<BranchMenu>() {
            menu.reading = Some(reading);
        }
    }

    /// Has a change made in the repository that the menu of branches is about.
    fn change_here(&mut self, op: Op, title: &str) {
        if let Some(menu) = self.dialog_as::<BranchMenu>() {
            let repository = menu.repository.clone();
            self.change_repository(&repository, op, title);
        }
    }

    fn new_branch_here(&mut self, tx: &mut Tx) {
        let Some(menu) = self.dialog_as::<BranchMenu>() else {
            return;
        };
        let from = menu.current().map(|branch| branch.name.clone());
        let repository = menu.repository.clone();
        let from = from.unwrap_or_else(|| "HEAD".into());
        self.ask_name(&repository, Named::BranchHere { from }, tx);
    }

    fn branch_line_pressed(&mut self, at: usize, tx: &mut Tx) {
        let Some(menu) = self.dialog_as::<BranchMenu>() else {
            return;
        };
        // It asks something: a key that is held down is no answer to it.
        if menu.deletes.is_some() {
            return;
        }
        menu.at = at;
        let repository = menu.repository.clone();
        match menu.deed(at) {
            // HEAD is on it already.
            None => self.close_dialog(),
            Some(Deed::Menu) => self.branch_line_menu(at, tx),
            Some(Deed::Ask) => self.new_branch_here(tx),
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
        // The menu is lent to itself, since opening a menu changes the window.
        let Some(dialog) = self.over.dialog.take() else {
            return;
        };
        if let Some(menu) = dialog::seen::<BranchMenu>(dialog.as_ref()) {
            menu.line_menu(self, at, None, tx);
        }
        self.over.dialog = Some(dialog);
        if let Some(menu) = self.dialog_as::<BranchMenu>() {
            menu.at = at;
        }
    }
}
