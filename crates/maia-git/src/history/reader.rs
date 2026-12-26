//! Reads `git log` on a thread of its own, no further than the list was scrolled: git is held
//! back by its full pipe, and ended with whoever reads.

use std::io;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::work::{self, lock};

use super::lanes::{Lanes, id};
use super::page::{FORMAT, FORMAT_WITH_BODY, PAGE, Page, Record};
use super::search::Query;
use super::shortcut::Shortcut;
use super::{Listing, Subject};
use crate::git::{Git, Heard, Stream};
use crate::repository::{Repository, odd};

/// What was found is handed over at least this often, so that the first matches of a rare word
/// show while git still walks.
const HAND_OVER: Duration = Duration::from_millis(16);
/// How long git may say nothing. Walking a million commits on a slow disk takes minutes.
const SILENCE: Duration = Duration::from_secs(600);
/// The longest message a commit may have to be shown.
const LONGEST_RECORD: usize = 32 << 20;

/// What the list and its reader share.
#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    /// The state has changed for the reader.
    news: Condvar,
}

#[derive(Debug, Default)]
struct State {
    /// How many commits the list wants in all.
    wanted: usize,
    ready: Vec<Page>,
    end: Option<Result<(), String>>,
    closed: bool,
}

/// The reader of one list. Dropping it ends git, however far it is.
#[derive(Debug)]
pub(super) struct Reader {
    shared: Arc<Shared>,
}

impl Reader {
    pub(super) fn start(repository: &Repository, listing: Listing, wake: &Wake) -> Self {
        let shared = Arc::new(Shared::default());
        lock(&shared.state).wanted = PAGE;
        let (theirs, repository, wake) = (shared.clone(), repository.clone(), wake.clone());
        let started = work::start("git log", move || {
            let end = read(&repository, &listing, &theirs, &wake);
            lock(&theirs.state).end = Some(end.map_err(|error| maia_base::say::error(&error)));
            wake.wake();
        });
        if started.is_none() {
            lock(&shared.state).end = Some(Err("There is no thread left to read it".into()));
        }
        Self { shared }
    }

    /// Asks for `count` commits in all.
    pub(super) fn want(&self, count: usize) {
        let mut state = lock(&self.shared.state);
        if count > state.wanted {
            state.wanted = count;
            self.shared.news.notify_one();
        }
    }

    /// What has come in since the last time, and the end if that was reached.
    pub(super) fn take(&self) -> (Vec<Page>, Option<Result<(), String>>) {
        let mut state = lock(&self.shared.state);
        (std::mem::take(&mut state.ready), state.end.clone())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        lock(&self.shared.state).closed = true;
        self.shared.news.notify_one();
    }
}

/// The options and paths of the `git log` for a listing.
fn arguments(listing: &Listing, has_head: bool) -> Vec<std::ffi::OsString> {
    let words = listing.query.as_ref().is_some_and(Query::has_words);
    let mut all: Vec<std::ffi::OsString> = ["log", "-z", "--no-color", "--decorate=full"]
        .map(Into::into)
        .to_vec();
    let mut add = |arg: &str| all.push(arg.into());
    add("--encoding=UTF-8");
    add(if words { FORMAT_WITH_BODY } else { FORMAT });
    for option in listing.query.iter().flat_map(Query::options) {
        add(&option);
    }
    match &listing.of {
        // In this order each line of work stays together, so lanes are short and few.
        Subject::Everything => ["--topo-order", "--branches", "--remotes", "--tags"].map(add),
        Subject::File(_) => ["--follow", "--no-ext-diff", "--no-textconv", "--no-color"].map(add),
    };
    if has_head {
        all.push("HEAD".into());
    }
    all.push("--".into());
    match &listing.of {
        // Following a file through its renames takes that one path only.
        Subject::File(path) => all.push(path.into()),
        Subject::Everything => {
            let paths = listing.query.iter().flat_map(Query::paths);
            all.extend(paths.map(Into::into));
        }
    }
    all
}

fn read(
    repository: &Repository,
    listing: &Listing,
    shared: &Shared,
    wake: &Wake,
) -> io::Result<()> {
    let git = Git::open(repository)?;
    // Before the first commit HEAD names nothing, and git would stop at it.
    let has_head = git.commit("HEAD")?.is_some();
    if !has_head && matches!(listing.of, Subject::File(_)) {
        return Ok(());
    }
    let shortcut = Shortcut::of(repository, listing.cache.as_deref());
    let begun = Instant::now();
    let tool = shortcut
        .taken(git.read()?)
        .args(arguments(listing, has_head));
    let lanes = matches!(listing.of, Subject::Everything) && listing.query.is_none();
    let mut feed = Feed::new(Stream::start(tool)?, lanes, shared, wake);
    let ended = feed.fill(PAGE, listing)?;
    let took = begun.elapsed();
    shortcut.leave_behind(&git, took);
    if !ended {
        while let Some(wanted) = feed.next_wish() {
            if feed.fill(wanted, listing)? {
                break;
            }
        }
    }
    Ok(())
}

/// The output of a running git, turned into pages.
struct Feed<'a> {
    git: Stream,
    /// Read from git, and how much of it was looked at.
    buffer: Vec<u8>,
    seen: usize,
    page: Page,
    /// Commits kept so far.
    kept: usize,
    handed_over: Instant,
    /// Whether the commits are a graph; else they go down one line.
    lanes: bool,
    graph: Lanes,
    shared: &'a Shared,
    wake: &'a Wake,
}

impl<'a> Feed<'a> {
    fn new(git: Stream, lanes: bool, shared: &'a Shared, wake: &'a Wake) -> Self {
        Self {
            git,
            buffer: Vec::new(),
            seen: 0,
            page: Page::default(),
            kept: 0,
            handed_over: Instant::now(),
            lanes,
            graph: Lanes::default(),
            shared,
            wake,
        }
    }

    /// Waits until more is wanted than is there; `None` when nobody listens any more.
    fn next_wish(&self) -> Option<usize> {
        let mut state = lock(&self.shared.state);
        while !state.closed && state.wanted <= self.kept {
            let waited = self.shared.news.wait(state);
            state = waited.unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        (!state.closed).then_some(state.wanted)
    }

    /// Reads until there are `wanted` commits in all. True when git has no more.
    fn fill(&mut self, wanted: usize, listing: &Listing) -> io::Result<bool> {
        let mut heard = Instant::now();
        while self.kept < wanted {
            if let Some(end) = self
                .buffer
                .get(self.seen..)
                .and_then(|rest| memchr::memchr(0, rest))
            {
                self.keep(self.seen + end, listing);
                self.seen += end + 1;
            } else {
                match self.read_more()? {
                    Heard::More => heard = Instant::now(),
                    Heard::Nothing if heard.elapsed() > SILENCE => {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    Heard::Nothing => {}
                    Heard::End => {
                        self.hand_over();
                        self.git.end()?;
                        return Ok(true);
                    }
                }
            }
            if self.page.len() >= PAGE || self.handed_over.elapsed() > HAND_OVER {
                self.hand_over();
            }
        }
        self.hand_over();
        Ok(false)
    }

    /// Reads what there is; waits a moment for it.
    fn read_more(&mut self) -> io::Result<Heard> {
        if lock(&self.shared.state).closed {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.buffer.drain(..self.seen);
        self.seen = 0;
        if self.buffer.len() > LONGEST_RECORD {
            return Err(odd("One of its commits is too long to read"));
        }
        self.git.read(&mut self.buffer)
    }

    /// Keeps the commit whose record ends at `end`, if it is one that is looked for.
    fn keep(&mut self, end: usize, listing: &Listing) {
        let record = self.buffer.get(self.seen..end).and_then(Record::parse);
        let Some(record) = record else { return };
        if listing.query.as_ref().is_some_and(|q| !q.finds(&record)) {
            return;
        }
        let row = if self.lanes {
            let parents = record.parent_names().map(id);
            self.graph.place(id(record.name()), parents)
        } else {
            super::lanes::Row::default()
        };
        self.page.push(&record, row);
        self.kept += 1;
    }

    fn hand_over(&mut self) {
        self.handed_over = Instant::now();
        if self.page.len() > 0 {
            lock(&self.shared.state)
                .ready
                .push(std::mem::take(&mut self.page));
            self.wake.wake();
        }
    }
}
