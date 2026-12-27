//! The history of a repository: its commits with their graph, a search among them, what one
//! file went through, and beside them the commit that is chosen or two that are compared.

mod keys;
mod list;
mod menu;
mod row;
mod search;

use std::path::{Path, PathBuf};

use maia_base::Wake;
use maia_git::Repository;
use maia_git::compare::Order;
use maia_git::history::{Browser, Commit, Found, tips};
use maia_git::job::{Job, take};
use maia_git::status::Counts;
use rune::{TextEdit, Tx};

pub use keys::Asked;
#[cfg(any(test, feature = "pictures"))]
pub use menu::Reset;

use super::naming::At;
use super::reader::{Reader, Told};

/// What the keyboard goes past with a page before the list was drawn.
const PAGE: usize = 12;

/// When this many commits more were read than there were above the one that the keyboard was at,
/// it is gone: one that was amended, or on a branch that was deleted.
const NEWER: usize = 1_000;

/// Where the keyboard is in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Spot {
    /// At what is not committed, above the commits.
    Changes,
    /// At a commit, by its name, so that it stays there when others come.
    Commit(String),
}

/// What was last seen of the log, to tell whether it has changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Known {
    len: usize,
    is_complete: bool,
    is_searched: bool,
    is_whole: bool,
}

/// The history as it is shown.
pub struct History {
    repository: Repository,
    wake: Wake,
    browser: Browser,
    spot: Spot,
    /// The row that `spot` is at.
    at: usize,
    /// The commit or the comparison beside the list.
    pub reader: Option<Reader>,
    /// The comparison that a commit in `reader` was opened from.
    behind: Option<Reader>,
    /// The keyboard is in the reader. In a narrow panel only one of the two is shown.
    pub is_inside: bool,
    /// What is typed in the search, while it is open.
    pub typed: Option<TextEdit>,
    /// The commit that waits for another to be compared with.
    marked: Option<At>,
    /// What is not committed, as the row above the commits says.
    changes: Counts,
    /// The widest row of the graph so far.
    lanes: u8,
    known: Known,
    /// Counts what changes the rows.
    version: u64,
    /// The rows in sight.
    page: usize,
    /// The place after the last commit in sight.
    last: usize,
    /// The row to bring in sight at the next chance.
    reveals: Option<usize>,
    is_side: bool,
    /// Where every branch was when the list was read, to tell when it is out of date.
    tips: Option<u64>,
    looking: Option<Job<std::io::Result<u64>>>,
    /// Something may have moved since that began.
    looks_again: bool,
}

impl History {
    /// Opens the history of `repository`. `cache` is where long ones are kept for next time.
    pub fn new(
        repository: &Repository,
        cache: Option<PathBuf>,
        wake: &Wake,
        is_side: bool,
    ) -> Self {
        Self {
            repository: repository.clone(),
            wake: wake.clone(),
            browser: Browser::open(repository, cache, wake),
            spot: Spot::Commit(String::new()),
            at: 0,
            reader: None,
            behind: None,
            is_inside: false,
            typed: None,
            marked: None,
            changes: Counts::default(),
            lanes: 1,
            known: Known::default(),
            version: 0,
            page: PAGE,
            last: 0,
            reveals: None,
            is_side,
            tips: None,
            looking: None,
            looks_again: true,
        }
    }

    /// The file whose history this is.
    pub fn file(&self) -> Option<&Path> {
        self.browser.file()
    }

    /// Whether what is not committed has a row: only in the whole history.
    fn has_changes_row(&self) -> bool {
        self.changes.paths > 0 && self.browser.query().is_none() && self.file().is_none()
    }

    /// The rows above the first commit.
    fn above(&self) -> usize {
        usize::from(self.has_changes_row())
    }

    fn rows(&self) -> usize {
        self.above() + self.browser.log().len()
    }

    fn commit_at(&self, row: usize) -> Option<Commit<'_>> {
        self.browser.log().get(row.checked_sub(self.above())?)
    }

    /// Takes in what was read. Whether anything is new.
    pub fn poll(&mut self, changes: Counts) -> bool {
        self.look_at_tips();
        let was_reloading = self.browser.is_reloading();
        self.browser.poll();
        let log = self.browser.log();
        let known = Known {
            len: log.len(),
            is_complete: log.is_complete(),
            is_searched: self.browser.query().is_some(),
            is_whole: self.file().is_none(),
        };
        let mut news = known != self.known
            || changes != self.changes
            || was_reloading && !self.browser.is_reloading();
        if news {
            self.widen(known);
            self.known = known;
            self.changes = changes;
            self.version += 1;
            self.find_spot();
        }
        news |= self.take_sought();
        for reader in [&mut self.reader, &mut self.behind].into_iter().flatten() {
            news |= reader.poll();
        }
        news
    }

    /// Whether something is still being read.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_busy(&self) -> bool {
        let is_reading = |reader: &Option<Reader>| reader.as_ref().is_some_and(Reader::is_busy);
        self.browser.is_reloading()
            || self.looking.is_some()
            || self.browser.log().is_empty() && !self.browser.log().is_complete()
            || is_reading(&self.reader)
            || is_reading(&self.behind)
    }

    /// Makes room for the lanes of commits that have come.
    fn widen(&mut self, known: Known) {
        let log = self.browser.log();
        let is_same = known.is_searched == self.known.is_searched
            && known.is_whole == self.known.is_whole
            && known.len >= self.known.len;
        let (from, start) = if is_same {
            (self.known.len, self.lanes)
        } else {
            (0, 1)
        };
        let widths = (from..known.len).map(|at| log.row(at).width());
        self.lanes = widths.fold(start, u8::max);
    }

    /// Finds the row that the keyboard was at, or the first commit.
    fn find_spot(&mut self) {
        let found = match &self.spot {
            Spot::Changes if self.has_changes_row() => Some(0),
            Spot::Changes => None,
            Spot::Commit(hash) if hash.is_empty() => None,
            Spot::Commit(hash) => {
                // The row it was at first; then all that is there.
                let log = self.browser.log();
                let is_it = |row: &usize| self.commit_at(*row).is_some_and(|it| it.hash() == hash);
                let near = [self.at, self.at + 1, self.at.saturating_sub(1)];
                match near.into_iter().find(is_it) {
                    Some(row) => Some(row),
                    None => match log.find(hash) {
                        Found::At(at) => Some(self.above() + at),
                        Found::NotYet if log.is_graph() && log.len() < self.at + NEWER => return,
                        Found::NotYet | Found::Nowhere => None,
                    },
                }
            }
        };
        if let Some(at) = found {
            self.at = at;
        } else if self.reader.is_none()
            || !self.is_inside
            || self.spot == Spot::Commit(String::new())
        {
            self.at = self.above();
            if let Some(commit) = self.commit_at(self.at) {
                self.spot = Spot::Commit(commit.hash().to_owned());
            }
        }
    }

    fn take_sought(&mut self) -> bool {
        match self.browser.sought() {
            Some(Found::At(at)) => {
                self.choose(self.above() + at);
                self.open_reader();
                self.reveals = Some(self.at);
                true
            }
            Some(Found::NotYet) | None => false,
            // It is not in this history, but it can be read all the same.
            Some(Found::Nowhere) => true,
        }
    }

    /// Puts the keyboard at a row.
    fn choose(&mut self, row: usize) {
        self.at = row.min(self.rows().saturating_sub(1));
        self.version += 1;
        if self.has_changes_row() && self.at == 0 {
            self.spot = Spot::Changes;
        } else if let Some(commit) = self.commit_at(self.at) {
            self.spot = Spot::Commit(commit.hash().to_owned());
        }
    }

    /// Shows the commit that the keyboard is at, unless it is there already.
    pub fn open_reader(&mut self) {
        let Some(commit) = self.commit_at(self.at) else {
            return;
        };
        let shown = self.reader.as_ref().and_then(Reader::told);
        if shown.is_some_and(|told| told.hash == commit.hash()) {
            return;
        }
        let reader = Reader::commit(&self.repository, &self.wake, commit, self.is_side);
        let before = self.reader.replace(reader);
        // A comparison is come back to.
        if let Some(before) = before.filter(|before| before.told().is_none()) {
            self.behind = Some(before);
        }
    }

    /// In a wide panel the commit that the keyboard is at is always beside the list. True when
    /// that has changed.
    pub fn follow(&mut self) -> bool {
        let is_comparing =
            self.behind.is_some() || self.reader.as_ref().is_some_and(|it| it.told().is_none());
        if self.is_inside || is_comparing || self.spot == Spot::Changes {
            return false;
        }
        let before = self.reader.as_ref().and_then(Reader::told);
        let hash = before.map(|told| told.hash.clone());
        self.open_reader();
        let now = self.reader.as_ref().and_then(Reader::told);
        now.map(|told| &told.hash) != hash.as_ref()
    }

    /// Goes to the commit called `hash` and opens it.
    pub fn go_to(&mut self, hash: &str) {
        self.browser.seek(hash);
        if self.browser.query().is_none() {
            self.typed = None;
        }
        self.known = Known::default();
        self.is_inside = true;
        self.take_sought();
    }

    /// Shows the commits that changed the file at `path`, which is within the work tree.
    pub fn show_file(&mut self, path: &Path) {
        self.typed = None;
        self.browser.show_file(path);
        self.start_over();
    }

    /// Shows the whole history again. False when it was there.
    fn show_everything(&mut self) -> bool {
        if self.file().is_none() {
            return false;
        }
        self.typed = None;
        self.browser.show_everything();
        self.start_over();
        true
    }

    /// Another list has come in place of the one that was there.
    fn start_over(&mut self) {
        self.reader = None;
        self.behind = None;
        self.is_inside = false;
        self.known = Known::default();
        self.version += 1;
        self.reveals = Some(self.at);
    }

    /// Compares two commits or branches, the old one first unless `order` finds otherwise.
    pub fn compare(&mut self, old: &str, new: &str, order: Order) {
        let names = [old.to_owned(), new.to_owned()];
        let reader = Reader::compare(&self.repository, &self.wake, names, order, self.is_side);
        self.reader = Some(reader);
        self.behind = None;
        self.is_inside = true;
    }

    /// A branch may have moved: the list is read anew if one has.
    pub fn look(&mut self) {
        self.looks_again = true;
    }

    fn look_at_tips(&mut self) {
        if let Some(Ok(now)) = take(&mut self.looking)
            && self.tips.replace(now).is_some_and(|before| before != now)
        {
            self.reload();
        }
        if self.looking.is_none() && std::mem::take(&mut self.looks_again) {
            let repository = self.repository.clone();
            let job = Job::ask("tips", &self.wake, move |cancel| {
                tips(&repository.until(cancel))
            });
            self.looking = Some(job);
        }
    }

    /// Reads everything anew: a branch has moved, or the person asks for it.
    pub fn reload(&mut self) {
        self.browser.reload(self.at.max(self.last) + list::AHEAD);
    }

    /// Shows changes side by side or not.
    pub fn turn(&mut self, is_side: bool) {
        self.is_side = is_side;
        for reader in [&mut self.reader, &mut self.behind].into_iter().flatten() {
            reader.turn(is_side);
        }
    }

    /// Whether there is a commit above the one in the reader, and one below.
    pub fn ways(&self) -> [bool; 2] {
        let is_whole = self.behind.is_none();
        [
            is_whole && self.at > self.above(),
            is_whole && self.at + 1 < self.rows(),
        ]
    }

    /// Goes to the commit `by` rows on, and opens it if one was open.
    pub fn step(&mut self, by: isize) {
        let to = self.at.saturating_add_signed(by);
        self.choose(to);
        if self.is_inside {
            self.choose(self.at.max(self.above()));
            self.open_reader();
        }
        self.reveals = Some(self.at);
    }

    /// Goes back by one step. False when there is nothing left to go back from.
    pub fn step_back(&mut self) -> bool {
        if let Some(reader) = &mut self.reader
            && self.is_inside
            && reader.step_back()
        {
            return true;
        }
        if let Some(behind) = self.behind.take() {
            self.reader = Some(behind);
            return true;
        }
        let is_comparing = self.reader.as_ref().is_some_and(|it| it.told().is_none());
        if is_comparing {
            self.reader = None;
        }
        if std::mem::take(&mut self.is_inside) || is_comparing {
            return true;
        }
        self.close_search() || self.show_everything()
    }

    /// Leaves what is beside the list, by one step, and nothing else.
    pub fn leave_reader(&mut self) {
        if self.is_inside || self.is_comparing() || self.is_large() {
            let was_inside = std::mem::replace(&mut self.is_inside, true);
            let is_large = self.is_large();
            self.step_back();
            self.is_inside = was_inside && is_large;
        }
    }

    fn is_large(&self) -> bool {
        self.reader.as_ref().is_some_and(Reader::is_large)
    }

    /// Whether going back leads to a comparison.
    pub fn came_from_comparison(&self) -> bool {
        self.behind.is_some()
    }

    /// The commit in a row, with the keyboard put there.
    pub fn told_at(&mut self, row: usize) -> Option<Told> {
        let told = self.commit_at(row).map(Told::of)?;
        self.choose(row);
        Some(told)
    }

    /// Whether a comparison is there, or what was opened from one.
    pub fn is_comparing(&self) -> bool {
        self.behind.is_some() || self.reader.as_ref().is_some_and(|it| it.told().is_none())
    }

    /// Brings the row that was gone to in sight.
    pub fn show_row(&mut self, id: crate::panels::Id, tx: &mut Tx) {
        if let Some(row) = self.reveals.take() {
            tx.scroll_into_view_in(list::key(id), list::row_key(self, row));
        }
    }
}

#[cfg(any(test, feature = "pictures"))]
impl History {
    /// Opens the first commit whose subject begins with `words`.
    pub fn open_called(&mut self, words: &str) {
        let is_it = |row: &usize| {
            let commit = self.commit_at(*row);
            commit.is_some_and(|commit| commit.subject().starts_with(words))
        };
        if let Some(row) = (0..self.rows()).find(is_it) {
            self.choose(row);
            self.open_reader();
            self.is_inside = true;
        }
    }

    /// Searches for `words` as if they were typed.
    pub fn type_search(&mut self, words: &str) {
        let mut typed = TextEdit::default();
        typed.insert(words);
        self.typed = Some(typed);
        self.browser.search(words);
    }
}
