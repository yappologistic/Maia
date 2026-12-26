//! Reads `git log` on a thread of its own, no further than the list was scrolled: git is held
//! back by its full pipe, and ended with whoever reads.

use std::io::{self, Read};
use std::process::{ChildStdout, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Running;
use maia_base::work::{self, lock};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::lanes::{Lanes, id};
use super::page::{FORMAT, FORMAT_WITH_BODY, PAGE, Page, Record};
use super::search::Query;
use super::shortcut::Shortcut;
use super::{Listing, Subject};
use crate::git::Git;
use crate::repository::{Repository, odd};

/// What was found is handed over at least this often, so that the first matches of a rare word
/// show while git still walks.
const HAND_OVER: Duration = Duration::from_millis(16);
/// How long git may say nothing. Walking a million commits on a slow disk takes minutes.
const SILENCE: Duration = Duration::from_secs(600);
/// How soon a reader that waits for git sees that nobody wants it any more.
const GLANCE: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 50_000_000,
};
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
    let running = tool.start(Stdio::null(), Stdio::piped(), Stdio::piped())?;
    let mut feed = Feed {
        lanes: matches!(listing.of, Subject::Everything) && listing.query.is_none(),
        ..Feed::new(running, shared, wake)?
    };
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
    running: Running,
    out: ChildStdout,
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
    fn new(mut running: Running, shared: &'a Shared, wake: &'a Wake) -> io::Result<Self> {
        let out = running.child.stdout.take();
        Ok(Self {
            out: out.ok_or_else(|| odd("git gave no output"))?,
            running,
            buffer: Vec::new(),
            seen: 0,
            page: Page::default(),
            kept: 0,
            handed_over: Instant::now(),
            lanes: false,
            graph: Lanes::default(),
            shared,
            wake,
        })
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
            } else if self.is_ready(&mut heard)? && !self.read_more()? {
                self.hand_over();
                self.check_end()?;
                return Ok(true);
            }
            if self.page.len() >= PAGE || self.handed_over.elapsed() > HAND_OVER {
                self.hand_over();
            }
        }
        self.hand_over();
        Ok(false)
    }

    /// Whether there is something to read; waits a moment for it.
    fn is_ready(&self, heard: &mut Instant) -> io::Result<bool> {
        if lock(&self.shared.state).closed {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut wait = [PollFd::new(&self.out, PollFlags::IN)];
        match poll(&mut wait, Some(&GLANCE)) {
            Ok(0) if heard.elapsed() > SILENCE => Err(io::ErrorKind::TimedOut.into()),
            Ok(0) | Err(rustix::io::Errno::INTR) => Ok(false),
            Ok(_) => {
                *heard = Instant::now();
                Ok(true)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Reads what there is; false at the end.
    fn read_more(&mut self) -> io::Result<bool> {
        const CHUNK: usize = 64 << 10;
        self.buffer.drain(..self.seen);
        self.seen = 0;
        let before = self.buffer.len();
        if before > LONGEST_RECORD {
            return Err(odd("One of its commits is too long to read"));
        }
        self.buffer.resize(before + CHUNK, 0);
        let read = self
            .out
            .read(self.buffer.get_mut(before..).unwrap_or_default());
        self.buffer
            .truncate(before + read.as_ref().map_or(0, |&n| n));
        Ok(read? > 0)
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

    /// git's output has ended: whether that was all, or it stopped at something.
    fn check_end(&mut self) -> io::Result<()> {
        const MOST_COMPLAINT: u64 = 4 << 10;
        let mut complaint = Vec::new();
        if let Some(errors) = self.running.child.stderr.take() {
            errors.take(MOST_COMPLAINT).read_to_end(&mut complaint)?;
        }
        if self.running.child.wait()?.success() {
            return Ok(());
        }
        let complaint = String::from_utf8_lossy(&complaint);
        Err(io::Error::other(crate::words::explain(&complaint)))
    }
}
