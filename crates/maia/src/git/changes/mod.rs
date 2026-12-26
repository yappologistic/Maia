//! What is not committed yet: the files to stage, whole or in parts, the conflicts to settle,
//! and the message of the commit.

mod conflicts;
mod deeds;
mod diff;
mod keys;
mod lines;
mod list;
mod message;

use std::path::{Path, PathBuf};

use maia_base::Wake;
use maia_git::Repository;
use maia_git::act::Finished;
use maia_git::changed::ChangedFile;
use maia_git::work::{self, List, OpenFile, WorkDiff};
use rune::TextEdit;

#[cfg(any(test, feature = "pictures"))]
pub use deeds::Deed;

use super::diff::Laid;

/// A row of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// The name of a list and how many files it has.
    Head(List),
    /// One of them.
    File(List, usize),
}

/// The lists, the message and the change of the file that is chosen.
pub struct Changes {
    repository: Repository,
    page: work::Page,
    /// The file the keyboard is at.
    at: Option<(List, PathBuf)>,
    /// Its place in its list, which the next one gets when it leaves.
    place: usize,
    /// The keyboard is at the change of that file. In a narrow panel only one of the two is
    /// shown.
    pub is_inside: bool,
    /// The line of the change that it is at.
    line: Option<usize>,
    pub summary: TextEdit,
    pub body: TextEdit,
    /// Lists that are folded: what is staged, and what is not.
    folded: [bool; 2],
    lines: Vec<Line>,
    /// How the lines of the open change lie.
    laid: Option<Laid>,
    is_side: bool,
    wraps: bool,
    across: f32,
    /// Counts what changes the rows.
    version: u64,
    /// A commit was made; when nothing is left the history is more of use.
    has_committed: bool,
}

const LISTS: [List; 2] = [List::Staged, List::Unstaged];

impl Changes {
    /// The changes of `repository`. `draft` is the message as it was left.
    pub fn new(
        repository: &Repository,
        wake: Wake,
        draft: Option<[String; 2]>,
        is_side: bool,
    ) -> Self {
        let mut page = work::Page::new(repository, wake);
        if let Some([summary, body]) = draft {
            page.draft.summary = summary;
            page.draft.body = body;
        }
        let mut changes = Self {
            repository: repository.clone(),
            page,
            at: None,
            place: 0,
            is_inside: false,
            line: None,
            summary: TextEdit::default(),
            body: TextEdit::default(),
            folded: [false; 2],
            lines: Vec::new(),
            laid: None,
            is_side,
            wraps: false,
            across: 0.0,
            version: 0,
            has_committed: false,
        };
        changes.take_message();
        changes
    }

    /// Takes in what was read. True when anything is new.
    pub fn poll(&mut self) -> bool {
        if !self.page.poll() {
            return false;
        }
        self.take_message();
        self.lay();
        true
    }

    /// Whether something is still being read.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        let is_open = |open: &OpenFile| open.shown.is_some() || open.trouble().is_some();
        self.page.work().is_none() && self.page.trouble().is_none()
            || !self.page.open().iter().all(is_open)
    }

    /// The fields show the message as the engine has it: that of the last commit has come, or
    /// it is empty after a commit.
    fn take_message(&mut self) {
        let draft = &self.page.draft;
        for (edit, text) in [
            (&mut self.summary, &draft.summary),
            (&mut self.body, &draft.body),
        ] {
            if edit.text != *text {
                *edit = TextEdit::default();
                edit.insert(text);
            }
        }
    }

    /// Something was typed.
    fn typed(&mut self) -> [String; 2] {
        self.page.draft.summary.clone_from(&self.summary.text);
        self.page.draft.body.clone_from(&self.body.text);
        [self.summary.text.clone(), self.body.text.clone()]
    }

    /// Lists the rows anew, and keeps the keyboard at a file that is there.
    fn lay(&mut self) {
        self.version += 1;
        self.lines = self.list_lines();
        self.stay();
        self.lay_change();
    }

    fn list_lines(&self) -> Vec<Line> {
        let Some(work) = self.page.work() else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        for (list, folded) in LISTS.into_iter().zip(self.folded) {
            let files = work.list(list);
            // An empty list of what is staged says where files go; one of changes says nothing.
            if files.is_empty() {
                continue;
            }
            lines.push(Line::Head(list));
            if !folded {
                lines.extend((0..files.len()).map(|at| Line::File(list, at)));
            }
        }
        lines
    }

    /// The file moved to the other list, or is gone. Who reads its change goes on reading; in the
    /// lists the keyboard is at the one that came in its place, so that one key after another
    /// takes file after file.
    fn stay(&mut self) {
        let Some(work) = self.page.work() else { return };
        let is_in = |list: List, path: &Path| work.list(list).iter().any(|it| it.path == path);
        let at = match self.at.take() {
            Some((list, path)) if is_in(list, &path) => Some((list, path)),
            Some((list, path)) => {
                let moved = LISTS.into_iter().find(|&list| is_in(list, &path));
                let moved = moved.map(|list| (list, path));
                let last = work.list(list).len().checked_sub(1);
                let next = last.and_then(|last| work.list(list).get(self.place.min(last)));
                let next = next.map(|file| (list, file.path.clone()));
                if self.is_inside {
                    moved.or(next)
                } else {
                    next.or(moved)
                }
            }
            None => None,
        };
        let first = || {
            // What is not staged is what is worked at.
            let mut lists = [List::Unstaged, List::Staged].into_iter();
            lists.find_map(|list| Some((list, work.list(list).first()?.path.clone())))
        };
        let at = at.or_else(first);
        if at.is_none() {
            self.is_inside = false;
        }
        self.open(at);
    }

    /// Puts the keyboard at a file, whose change is read.
    fn open(&mut self, at: Option<(List, PathBuf)>) {
        let is_new = self.at != at;
        let open: Vec<(List, PathBuf)> = self
            .page
            .open()
            .iter()
            .map(|open| (open.list, open.path.clone()))
            .collect();
        for (list, path) in &open {
            if at.as_ref().is_none_or(|(l, p)| (l, p) != (list, path)) {
                self.page.toggle(*list, path);
            }
        }
        if let Some((list, path)) = &at
            && !open.iter().any(|it| (&it.0, &it.1) == (list, path))
        {
            self.page.toggle(*list, path);
        }
        self.at = at;
        let place = self.at.as_ref().and_then(|(list, path)| {
            let files = self.page.work()?.list(*list);
            files.iter().position(|it| it.path == *path)
        });
        self.place = place.unwrap_or(self.place);
        if is_new {
            self.across = 0.0;
            self.line = None;
            self.lay_change();
        }
    }

    fn shown(&self) -> Option<&OpenFile> {
        let (list, path) = self.at.as_ref()?;
        self.page.open_file(*list, path)
    }

    fn work_diff(&self) -> Option<&WorkDiff> {
        self.shown()?.shown.as_ref()
    }

    fn lay_change(&mut self) {
        self.version += 1;
        let laid = self.work_diff().and_then(|shown| {
            let is_plain = shown.conflicts.is_empty() && shown.diff.nothing.is_none();
            let (_, path) = self.at.as_ref()?;
            is_plain.then(|| Laid::new(&shown.diff, path, self.is_side))
        });
        self.laid = laid;
        self.stay_at_line();
    }

    fn file(&self, list: List, at: usize) -> Option<&ChangedFile> {
        self.page.work()?.list(list).get(at)
    }

    /// The file the keyboard is at, with its list.
    fn chosen(&self) -> Option<(List, &ChangedFile)> {
        let (list, path) = self.at.as_ref()?;
        let files = self.page.work()?.list(*list);
        Some((*list, files.iter().find(|it| it.path == *path)?))
    }

    /// The place of the keyboard among the rows.
    fn row_at(&self) -> Option<usize> {
        let (list, path) = self.at.as_ref()?;
        let is_it = |line: &Line| {
            matches!(line, Line::File(l, at) if l == list
                && self.file(*l, *at).is_some_and(|it| it.path == *path))
        };
        self.lines.iter().position(is_it)
    }

    /// Whether nothing is changed and nothing was stopped part way.
    pub fn is_clean(&self) -> bool {
        self.page
            .work()
            .is_some_and(|work| work.is_empty() && work.doing.is_none())
    }

    /// Whether there is nothing to list or to commit, so that one thing is said of all.
    pub fn has_nothing(&self) -> bool {
        let is_amending = self.page.draft.is_amending();
        self.page.trouble().is_some() || self.is_clean() && !is_amending
    }

    /// Whether a commit was just made and nothing is left to do here. Told once.
    pub fn is_done(&mut self) -> bool {
        let is_done = self.has_committed && self.is_clean() && !self.page.draft.is_amending();
        if is_done {
            self.has_committed = false;
        }
        is_done
    }

    /// Something in the work tree has changed.
    pub fn reread(&mut self) {
        self.page.reread();
    }

    /// A change of this work tree has ended.
    pub fn finished(&mut self, finished: &Finished) {
        self.page.finished(&finished.op, &finished.result);
        let is_commit = matches!(finished.op, maia_git::act::Op::Commit { .. });
        self.has_committed |= is_commit && finished.result.is_ok();
        self.take_message();
    }

    /// Shows changes side by side or not.
    pub fn turn(&mut self, is_side: bool) {
        if self.is_side == is_side {
            return;
        }
        self.is_side = is_side;
        self.across = 0.0;
        self.lay_change();
    }

    /// Goes back by one step. False when there is nothing to go back from.
    pub fn step_back(&mut self) -> bool {
        std::mem::take(&mut self.is_inside)
    }
}

#[cfg(any(test, feature = "pictures"))]
impl Changes {
    /// Goes to a file that is not staged.
    pub fn go_to_named(&mut self, name: &str) {
        self.open(Some((List::Unstaged, PathBuf::from(name))));
    }

    /// Picks the first two changed lines of the open change.
    pub fn pick_some(&mut self) {
        self.is_inside = true;
        let Some((list, path)) = self.at.clone() else {
            return;
        };
        let lines = self.work_diff().map_or(&[][..], |shown| shown.diff.lines());
        let is_changed = |line: &maia_git::diff::Line| line.kind != maia_git::diff::LineKind::Same;
        let picks: Vec<usize> = (0..lines.len())
            .filter(|&at| lines.get(at).is_some_and(is_changed))
            .take(2)
            .collect();
        for at in picks {
            self.page.pick(list, &path, at, false);
        }
    }
}

#[cfg(test)]
impl Changes {
    /// Whether the file the keyboard is at is staged, and its path.
    pub fn at_named(&self) -> Option<(bool, String)> {
        let (list, path) = self.at.as_ref()?;
        Some((*list == List::Staged, path.to_string_lossy().into_owned()))
    }

    /// The files listed as staged.
    pub fn staged(&self) -> Vec<String> {
        let work = self.page.work();
        let files = work.map(|work| work.list(List::Staged)).unwrap_or_default();
        files
            .iter()
            .map(|it| it.path.display().to_string())
            .collect()
    }

    /// The first line of the open change that has `words`.
    pub fn line_with(&self, words: &str) -> Option<usize> {
        let diff = &self.work_diff()?.diff;
        (0..diff.lines().len()).find(|&at| diff.text(at).contains(words))
    }
}
