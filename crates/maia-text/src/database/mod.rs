//! SQLite databases, read by the `sqlite3` program: the tables and views, how many rows they
//! have, and the first of these.
//!
//! Only questions written here are asked, and the file cannot change by them. What is in it cannot
//! make the program do anything else either.

mod query;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::{ffi::OsString, fmt};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::{self, Cancel, CancelOnDrop, lock};

use crate::table::Table;
use query::Reader;

/// Rows shown of a table.
pub const ROWS: usize = 500;
/// Tables and views that are listed.
const MOST_ENTRIES: usize = 10_000;
/// Those whose rows are counted. Each takes a moment of its own.
const MOST_COUNTED: usize = 200;

/// Whether a file of this name is likely a database. [`is_database`] knows by what is in it.
pub fn is_database_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    matches!(extension, Some("sqlite" | "sqlite3" | "db" | "db3"))
}

/// Whether a file that starts like this is a database.
pub fn is_database(start: &[u8]) -> bool {
    start.starts_with(b"SQLite format 3\0")
}

/// What an entry of a database is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Rows that are stored.
    Table,
    /// Rows that are worked out from others.
    View,
}

/// A table or view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// How many rows it has, once they are counted.
    pub rows: Option<u64>,
}

/// Why something cannot be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// There is no `sqlite3`.
    NoProgram,
    /// It is damaged, encrypted, or no database.
    Database,
    /// It uses something that is not there, or takes too long.
    Table,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoProgram => "Install sqlite3 to see what is in it",
            Self::Database => "Can’t read this database",
            Self::Table => "Can’t read this table",
        })
    }
}

/// A database that is being looked at.
pub struct Database {
    shared: Arc<Shared>,
    /// Of the listing and counting.
    _cancel: CancelOnDrop,
    /// Of the rows that are read now.
    reading: Option<(usize, CancelOnDrop)>,
    is_behind: bool,
}

struct Shared {
    wake: Wake,
    state: Mutex<State>,
}

/// The rows that were read last, and of which entry they are.
type Rows = (usize, Result<Arc<Table>, Unreadable>);

#[derive(Default)]
struct State {
    reader: Option<Reader>,
    entries: Option<Result<Arc<Vec<Entry>>, Unreadable>>,
    rows: Option<Rows>,
}

impl Database {
    /// Begins to read the database at `path`. For a worker, as it looks at the disk.
    pub fn open(path: &Path, tools: &Tools, wake: Wake) -> Self {
        let shared = Arc::new(Shared {
            wake,
            state: Mutex::default(),
        });
        let cancel = Cancel::new();
        let begin = {
            let (shared, path) = (Arc::clone(&shared), path.to_owned());
            let (tools, cancel) = (tools.clone(), cancel.clone());
            move || shared.list(&path, &tools, &cancel)
        };
        if work::start("database", begin).is_none() {
            lock(&shared.state).entries = Some(Err(Unreadable::Database));
        }
        Self {
            shared,
            _cancel: CancelOnDrop(cancel),
            reading: None,
            is_behind: has_journal(path),
        }
    }

    /// Whether some program has changes to it that are in a file of their own yet (its write-ahead
    /// log). They are not shown.
    pub fn is_behind(&self) -> bool {
        self.is_behind
    }

    /// The tables, then the views, by name. `None` while they are read.
    pub fn entries(&self) -> Option<Result<Arc<Vec<Entry>>, Unreadable>> {
        lock(&self.shared.state).entries.clone()
    }

    /// Reads the first rows of an entry. Those of another are forgotten, or no longer read.
    /// It does nothing before the entries are there.
    pub fn show(&mut self, entry: usize) {
        if self
            .reading
            .as_ref()
            .is_some_and(|(reading, _)| *reading == entry)
        {
            return;
        }
        let mut state = lock(&self.shared.state);
        state.rows = None;
        let (Some(reader), Some(Ok(entries))) = (&state.reader, &state.entries) else {
            return;
        };
        let Some(name) = entries.get(entry).map(|entry| entry.name.clone()) else {
            return;
        };
        let cancel = Cancel::new();
        let reader = reader.with_cancel(cancel.clone());
        drop(state);
        self.reading = Some((entry, CancelOnDrop(cancel.clone())));
        let shared = Arc::clone(&self.shared);
        let read = move || {
            let rows = reader.rows(&name).map(Arc::new);
            let mut state = lock(&shared.state);
            if !cancel.is_cancelled() {
                state.rows = Some((entry, rows));
                drop(state);
                shared.wake.wake();
            }
        };
        if work::start("database rows", read).is_none() {
            lock(&self.shared.state).rows = Some((entry, Err(Unreadable::Table)));
        }
    }

    /// The first rows of an entry, if it was asked for last; `None` while they are read.
    pub fn rows(&self, entry: usize) -> Option<Result<Arc<Table>, Unreadable>> {
        let state = lock(&self.shared.state);
        let (_, rows) = state.rows.as_ref().filter(|(of, _)| *of == entry)?;
        Some(rows.clone())
    }
}

impl Shared {
    fn list(&self, path: &Path, tools: &Tools, cancel: &Cancel) {
        let reader = Reader::new(path, tools, cancel);
        let entries = match &reader {
            Some(reader) => reader.entries().map(Arc::new),
            None => Err(Unreadable::NoProgram),
        };
        {
            let mut state = lock(&self.state);
            state.reader.clone_from(&reader);
            state.entries = Some(entries.clone());
        }
        self.wake.wake();
        let (Some(reader), Ok(entries)) = (reader, entries) else {
            return;
        };
        for (at, entry) in entries.iter().enumerate().take(MOST_COUNTED) {
            let count = reader.count(entry);
            if cancel.is_cancelled() {
                return;
            }
            let mut state = lock(&self.state);
            if let Some(Ok(entries)) = &mut state.entries
                && let Some(entry) = Arc::make_mut(entries).get_mut(at)
            {
                entry.rows = count;
            }
            drop(state);
            self.wake.wake();
        }
    }
}

/// Whether there is a write-ahead log with something in it.
fn has_journal(path: &Path) -> bool {
    let mut name = OsString::from(path);
    name.push("-wal");
    std::fs::metadata(name).is_ok_and(|about| about.len() > 0)
}
