//! Search Code: text in the files of a project, with the lines around it, and what was left to
//! do in its comments.

mod ink;
mod view;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use maia_base::say;
use maia_find::code::{FileHits, MAX_MATCHES, Place, Query, Search, TODO_TAGS};
use maia_find::project::with_line;
use maia_ui::to_be_replaced;
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use super::rows::{self, step};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::finder::How;
use crate::keys;

const LIST: &str = "code/list";
/// The key of the field that says what to look for, and of the one that says in which files.
const FIELD: &str = "code/field";
const FILES: &str = "code/files";

pub(super) struct Code {
    folder: PathBuf,
    typed: TextEdit,
    files: TextEdit,
    /// The choices; the texts of the fields go in when it is asked.
    query: Query,
    /// Look through the project the folder is in.
    project: bool,
    search: Option<Search>,
    /// What is listed is still that of the question before.
    old: bool,
    /// The search has ended and was drawn so.
    done: bool,
    found: Vec<FileHits>,
    wrong: Option<String>,
    closed: HashSet<PathBuf>,
    lines: Vec<Line>,
    at: usize,
    pen: ink::Pen,
}

/// A row: the numbers are places in `found` and in the hits of that file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    File(usize),
    /// The line before a hit, or after it.
    Beside(usize, usize, bool),
    Hit(usize, usize),
    Binary(usize),
    /// Lines of the file that are not listed.
    More(usize, usize),
}

/// Something that can be switched, with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Case,
    Word,
    Regex,
    Todo,
    All,
    Project,
}

pub(super) fn open(app: &mut App, todo: bool) {
    let kept = app.find.code.clone().filter(|_| !todo);
    let (mut query, project) = kept.unwrap_or((Query::default(), true));
    if let Some(text) = app.tab().not_found() {
        text.clone_into(&mut query.text);
    }
    open_with(app, Query { todo, ..query }, project);
}

/// Opens it on `query`, in the whole project or in the folder that is shown.
pub(super) fn open_with(app: &mut App, query: Query, project: bool) {
    let mut code = Code {
        folder: app.tab().path.clone(),
        // What was searched for last is there, and gone with the first letter typed.
        typed: to_be_replaced(&query.text),
        files: TextEdit::new(&query.files),
        query,
        project,
        search: None,
        old: false,
        done: true,
        found: Vec::new(),
        wrong: None,
        closed: HashSet::new(),
        lines: Vec::new(),
        at: 0,
        pen: ink::Pen::default(),
    };
    code.start(app);
    app.show(code);
}

impl Code {
    fn is_on(&self, choice: Choice) -> bool {
        match choice {
            Choice::Case => self.query.case,
            Choice::Word => self.query.word,
            Choice::Regex => self.query.regex,
            Choice::Todo => self.query.todo,
            Choice::All => self.query.all,
            Choice::Project => self.project,
        }
    }

    fn switch(&mut self, app: &mut App, choice: Choice) -> News {
        let on = match choice {
            Choice::Case => &mut self.query.case,
            Choice::Word => &mut self.query.word,
            Choice::Regex => &mut self.query.regex,
            Choice::Todo => &mut self.query.todo,
            Choice::All => &mut self.query.all,
            Choice::Project => &mut self.project,
        };
        *on = !*on;
        self.start(app);
        News::Some
    }

    /// Looks for what is typed, in place of what was looked for before.
    fn start(&mut self, app: &mut App) {
        self.query.text.clone_from(&self.typed.text);
        self.query.files.clone_from(&self.files.text);
        if !self.query.todo {
            app.find.code = Some((self.query.clone(), self.project));
        }
        self.search = None;
        self.wrong = None;
        self.old = true;
        self.done = false;
        if self.query.text.trim().is_empty() && !self.query.todo {
            self.found.clear();
            return self.lay();
        }
        let folders = &app.engines.around.folders;
        let place = Place {
            folder: self.folder.clone(),
            project: self.project,
            home: folders.home.clone(),
            ignore: Some(folders.config.join("git/ignore")),
        };
        match Search::start(place, &self.query, app.engines.bell.wake()) {
            Ok(search) => self.search = Some(search),
            Err(why) => {
                self.wrong = Some(why).filter(|why| !why.is_empty());
                self.found.clear();
                self.lay();
            }
        }
    }

    /// Takes in what was found. True when there is something new to see.
    fn take(&mut self) -> bool {
        let Some(search) = &self.search else {
            return false;
        };
        let done = search.done();
        let found = search.take();
        let ended = done && !std::mem::replace(&mut self.done, done);
        if found.is_empty() && !ended {
            return false;
        }
        if self.old && (done || !found.is_empty()) {
            // The list of the question before gives way at once, not to an empty one.
            self.old = false;
            self.found.clear();
            self.closed.clear();
            self.at = 0;
        }
        self.found.extend(found);
        self.lay();
        true
    }

    /// Works out the rows. A line that is beside two hits is listed once.
    fn lay(&mut self) {
        self.lines.clear();
        for (file, found) in self.found.iter().enumerate() {
            self.lines.push(Line::File(file));
            if self.closed.contains(&found.path) {
                continue;
            }
            if found.binary {
                self.lines.push(Line::Binary(file));
                continue;
            }
            let mut last = 0;
            for (at, hit) in found.hits.iter().enumerate() {
                if hit.before.is_some() && hit.line > last + 1 {
                    self.lines.push(Line::Beside(file, at, true));
                }
                self.lines.push(Line::Hit(file, at));
                last = hit.line;
                let next = found.hits.get(at + 1).map(|next| next.line);
                if hit.after.is_some() && next != Some(hit.line + 1) {
                    self.lines.push(Line::Beside(file, at, false));
                    last = hit.line + 1;
                }
            }
            let more = found.total.saturating_sub(found.hits.len());
            if more > 0 {
                self.lines.push(Line::More(file, more));
            }
        }
        if !self.stops(self.at) {
            self.at = (0..self.lines.len())
                .find(|at| self.stops(*at))
                .unwrap_or(0);
        }
    }

    /// Whether the keyboard stops at a row: at each line found, and at files that show none.
    fn stops(&self, at: usize) -> bool {
        match self.lines.get(at) {
            Some(Line::Hit(..) | Line::Binary(_)) => true,
            Some(Line::File(file)) => self
                .found
                .get(*file)
                .is_some_and(|found| self.closed.contains(&found.path)),
            _ => false,
        }
    }

    fn move_on(&mut self, event: &KeyEvent) -> bool {
        let stops: Vec<usize> = (0..self.lines.len()).filter(|at| self.stops(*at)).collect();
        let mut place = stops.iter().position(|at| *at == self.at).unwrap_or(0);
        if !step(&mut place, stops.len(), event, false) {
            return false;
        }
        if let Some(at) = stops.get(place) {
            self.at = *at;
        }
        true
    }

    /// The file and the line of a row.
    fn target(&self, at: usize) -> Option<(&Path, Option<u32>)> {
        let (file, hit) = match *self.lines.get(at)? {
            Line::File(file) | Line::Binary(file) | Line::More(file, _) => (file, None),
            Line::Hit(file, hit) | Line::Beside(file, hit, _) => (file, Some(hit)),
        };
        let found = self.found.get(file)?;
        let line = hit.and_then(|hit| found.hits.get(hit)).map(|hit| hit.line);
        Some((&found.path, line))
    }

    fn choose(&mut self, app: &mut App, at: usize, show: bool) -> News {
        self.at = at;
        let Some((path, line)) = self.target(at) else {
            return News::Some;
        };
        let path = path.to_path_buf();
        if show {
            if let Some(line) = line {
                app.note_line(path.clone(), line);
            }
            return app.show_found(path, false, How::Here);
        }
        app.edit_at(path, line);
        News::Some
    }

    fn copy(&self, app: &mut App, tx: &mut Tx) -> News {
        let Some((path, line)) = self.target(self.at) else {
            return News::None;
        };
        let root = self.search.as_ref().and_then(Search::root);
        let short = root.and_then(|root| path.strip_prefix(root).ok());
        let path = short.unwrap_or(path).display().to_string();
        let place = line.map_or(path.clone(), |line| with_line(&path, line));
        app.notices.say(format!("Copied {place}"));
        tx.copy(place);
        News::Some
    }

    fn fold(&mut self, file: usize) -> News {
        let Some(path) = self.found.get(file).map(|found| found.path.clone()) else {
            return News::None;
        };
        if !self.closed.remove(&path) {
            self.closed.insert(path);
        }
        // The keyboard stays at its line, or at the file that took it in.
        let here = self.lines.get(self.at).copied();
        self.lay();
        let place = |line| self.lines.iter().position(|it| *it == line);
        let at = here.and_then(place).or_else(|| place(Line::File(file)));
        let mut below = at.unwrap_or(0)..self.lines.len();
        self.at = below.find(|at| self.stops(*at)).unwrap_or(0);
        News::Some
    }

    fn is_busy(&self) -> bool {
        self.search.is_some() && !self.done
    }

    /// The line at the foot.
    fn told(&self, app: &App) -> String {
        let Some(search) = &self.search else {
            return String::new();
        };
        if self.old {
            return String::new();
        }
        let lines: usize = self.found.iter().map(|file| file.hits.len()).sum();
        let binary = self.found.iter().filter(|file| file.binary).count();
        let mut parts = Vec::new();
        if self.query.todo {
            for (at, tag) in TODO_TAGS.iter().enumerate() {
                let count = self.found.iter().filter_map(|file| file.tags.get(at));
                let count: u32 = count.sum();
                if count > 0 {
                    parts.push(format!("{} {tag}", say::number(u64::from(count))));
                }
            }
        } else if lines + binary > 0 {
            let lines = say::count(lines, "line", "lines");
            let files = say::count(self.found.len(), "file", "files");
            parts.push(format!("{lines} in {files}"));
        }
        if parts.is_empty() && self.done {
            let files = say::count(search.searched(), "file", "files");
            parts.push(format!("Nothing in {files}"));
        }
        if let Some(root) = search.root() {
            parts.push(app.short(root));
        }
        if search.capped() {
            let most = say::number(MAX_MATCHES as u64);
            parts.push(format!("stopped at {most} lines"));
        } else if !self.done {
            parts.push("searching…".into());
        }
        parts.join(" · ")
    }
}

impl Dialog for Code {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        view::view(self, app, cx)
    }

    fn typed(&mut self, app: &mut App, letter: &str, tx: &mut Tx) -> bool {
        self.typed.insert(letter);
        self.start(app);
        tx.focus(FIELD, false);
        true
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if let Some(letter) = keys::switch(event) {
            let choice = match letter.as_str() {
                "c" => Choice::Case,
                "w" => Choice::Word,
                "r" => Choice::Regex,
                "t" => Choice::Todo,
                "a" => Choice::All,
                "p" => Choice::Project,
                _ => return News::None,
            };
            return self.switch(app, choice);
        }
        if self.move_on(event) {
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if event.key == Key::Tab && !event.mods.cmd && tx.text_focused() {
            let in_files = tx.focused().is_some_and(|key| key.ends_with(FILES));
            tx.focus(if in_files { FIELD } else { FILES }, false);
            return News::Some;
        }
        if event.is_command('c') && event.mods.shift {
            return self.copy(app, tx);
        }
        if rows::is_return(event, tx) {
            return self.choose(app, self.at, event.mods.cmd);
        }
        News::None
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if !self.take() {
            return News::None;
        }
        tx.instant();
        News::Some
    }

    fn waits(&self, event: &KeyEvent, tx: &Tx) -> bool {
        self.old && self.search.is_some() && rows::is_return(event, tx)
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        Self::is_busy(self)
    }
}
