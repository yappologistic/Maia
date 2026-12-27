//! What is using a file, a folder or a network port: the programs that have it open, run from it
//! or work inside it, and those that listen. The person's own can be asked to stop, and made to
//! when they don't.
//!
//! Maia itself is never listed, for it can't be stopped from here. Of other people's programs
//! only the ports can be seen.

mod port;
mod process;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use maia_base::Wake;
use maia_base::say;
use maia_base::work::{Cancel, CancelOnDrop, start};

use crate::sys::{ports, programs};

pub use port::Port;
pub use process::{Hold, How, Process};

/// How long a program has to end before it is offered to be made to.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long one that was made to end takes at most.
const AT_ONCE: Duration = Duration::from_secs(1);

/// What is asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// These files and folders, and all in them.
    Paths(Vec<PathBuf>),
    /// Every port that something listens on.
    Ports,
}

/// A program that uses a path, or a port with the program behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The program; `None` for another person's behind a port.
    pub process: Option<Process>,
    /// How it uses the path.
    pub hold: Option<Hold>,
    /// The port.
    pub port: Option<Port>,
}

enum News {
    /// What the look of this number found.
    Rows(u32, Vec<Row>),
    /// What was stopped, whether it was made to, and whether it is gone.
    Stopped(Process, bool, bool),
}

/// The programs that use something. Dropping it stops looking, and no program.
pub struct Holders {
    what: What,
    query: String,
    rows: Vec<Row>,
    shown: Vec<usize>,
    looked: bool,
    looking: Option<CancelOnDrop>,
    /// Looks begun. Only what the last of them finds is news.
    looks: u32,
    stopping: Vec<Process>,
    stubborn: Vec<Process>,
    outlasted: Option<Process>,
    said: Option<String>,
    tell: Sender<News>,
    news: Receiver<News>,
    wake: Wake,
}

impl Holders {
    /// Starts looking.
    pub fn start(what: What, wake: Wake) -> Self {
        let mut holders = Self::empty(what, wake);
        holders.look();
        holders
    }

    fn empty(what: What, wake: Wake) -> Self {
        let (tell, news) = channel();
        Self {
            what,
            query: String::new(),
            rows: Vec::new(),
            shown: Vec::new(),
            looked: false,
            looking: None,
            looks: 0,
            stopping: Vec::new(),
            stubborn: Vec::new(),
            outlasted: None,
            said: None,
            tell,
            news,
            wake,
        }
    }

    /// One that knows these rows and looks for others only when it is told to: for pictures, and
    /// for tests that must not depend on what runs on the computer.
    pub fn known(what: What, rows: Vec<Row>) -> Self {
        let mut holders = Self::empty(what, Wake::none());
        holders.shown = (0..rows.len()).collect();
        holders.rows = rows;
        holders.looked = true;
        holders
    }

    /// Looks again, unless it is looking.
    pub fn refresh(&mut self) {
        if self.looking.is_none() {
            self.said = None;
            self.look();
        }
    }

    fn look(&mut self) {
        let cancel = Cancel::new();
        // One under way has seen less than there is now.
        self.looking = Some(CancelOnDrop(cancel.clone()));
        self.looks += 1;
        let look = self.looks;
        let (what, tell, wake) = (self.what.clone(), self.tell.clone(), self.wake.clone());
        start("holders", move || {
            let rows = match what {
                What::Paths(paths) => programs::holding(&paths, &cancel)
                    .into_iter()
                    .map(|(process, hold)| Row {
                        process: Some(process),
                        hold: Some(hold),
                        port: None,
                    })
                    .collect(),
                What::Ports => ports::rows(&cancel),
            };
            if !cancel.is_cancelled() && tell.send(News::Rows(look, rows)).is_ok() {
                wake.wake();
            }
        });
    }

    /// Takes in what is new. True when something changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(piece) = self.news.try_recv() {
            changed = true;
            match piece {
                News::Rows(look, _) if look != self.looks => {}
                News::Rows(_, rows) => {
                    self.rows = rows;
                    self.looked = true;
                    self.looking = None;
                    self.sift();
                }
                News::Stopped(process, forced, gone) => {
                    self.stopping.retain(|one| *one != process);
                    let name = format!("{} ({})", process.name, process.pid);
                    self.said = Some(match (gone, forced) {
                        (true, _) => format!("Stopped {name}"),
                        (false, true) => format!("{name} couldn't be stopped"),
                        (false, false) => format!("{name} is still running"),
                    });
                    if !gone && !forced {
                        self.stubborn.push(process.clone());
                        self.outlasted = Some(process);
                    }
                    self.look();
                }
            }
        }
        changed
    }

    /// Shows the ports whose number begins with `query`, and the programs with it in their name.
    pub fn ask(&mut self, query: &str) {
        self.query = query.trim().to_lowercase();
        self.sift();
    }

    fn sift(&mut self) {
        let query = &self.query;
        let fits = |row: &Row| {
            let port = row.port.as_ref().map(|port| port.number.to_string());
            let name = row.process.as_ref().map(|one| one.name.to_lowercase());
            port.is_some_and(|port| port.starts_with(query))
                || name.is_some_and(|name| name.contains(query))
        };
        self.shown = (0..self.rows.len())
            .filter(|&at| query.is_empty() || self.rows.get(at).is_some_and(fits))
            .collect();
    }

    /// How many rows are shown.
    pub fn count(&self) -> usize {
        self.shown.len()
    }

    /// One of them.
    pub fn row(&self, row: usize) -> Option<&Row> {
        self.rows.get(*self.shown.get(row)?)
    }

    /// Whether `process` was asked to end and has not answered yet.
    pub fn is_stopping(&self, process: &Process) -> bool {
        self.stopping.contains(process)
    }

    /// Whether `process` stayed when it was asked to end, so that it can only be made to.
    pub fn is_stubborn(&self, process: &Process) -> bool {
        self.stubborn.contains(process)
    }

    /// The program that has just outlasted being asked, once: the next question is whether to
    /// force it.
    pub fn take_outlasted(&mut self) -> Option<Process> {
        self.outlasted.take()
    }

    /// Asks one of the person's own programs to end, or with `force` ends it. The person has
    /// said yes to [`question`](Self::question) before.
    pub fn stop(&mut self, process: &Process, force: bool) {
        if !process.is_mine || self.is_stopping(process) {
            return;
        }
        self.stubborn.retain(|one| one != process);
        self.stopping.push(process.clone());
        let (process, tell, wake) = (process.clone(), self.tell.clone(), self.wake.clone());
        start("stop", move || {
            let patience = if force { AT_ONCE } else { PATIENCE };
            let gone = process.stop(force, patience);
            if tell.send(News::Stopped(process, force, gone)).is_ok() {
                wake.wake();
            }
        });
    }

    /// What is asked before a program is stopped.
    pub fn question(process: &Process, force: bool) -> String {
        let name = format!("{} ({})", process.name, process.pid);
        if force {
            format!("Force {name} to stop? Anything it hasn't saved is lost.")
        } else {
            format!("Stop {name}? It may lose what it hasn't saved.")
        }
    }

    /// What came of the last stop.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    /// The title of the list.
    pub fn title(&self) -> String {
        match &self.what {
            What::Ports => "What's using a port".into(),
            What::Paths(paths) => match paths.as_slice() {
                [one] => {
                    let name = one.file_name().unwrap_or(one.as_os_str());
                    format!("What's using “{}”", maia_base::names::shown(name))
                }
                many => format!("What's using {}", say::count(many.len(), "item", "items")),
            },
        }
    }

    /// What is said where the rows would be, when there are none.
    pub fn empty_note(&self) -> &'static str {
        match (&self.what, self.looked, self.rows.is_empty()) {
            (_, false, _) => "Looking…",
            (_, true, false) => "No port like that",
            (What::Ports, ..) => "Nothing is listening on a port",
            (What::Paths(_), ..) => {
                "Nothing of yours is using it. Other users' programs can only be seen with \
                 administrator access."
            }
        }
    }
}

#[cfg(test)]
mod tests;
