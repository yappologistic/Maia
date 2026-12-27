use std::path::PathBuf;
use std::time::Duration;

use crate::sys::programs;

/// A program that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    /// Its number.
    pub pid: u32,
    /// When it started, as the system counts: a number used again is another process.
    pub start: u64,
    /// The program's name.
    pub name: String,
    /// Whether it is of the person who runs Maia.
    pub is_mine: bool,
    /// Whose it is, where that has a name.
    pub owner: Option<String>,
}

/// What a process does with a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// It has the file open.
    Open,
    /// It works in the folder.
    Inside,
    /// It is the program.
    Runs,
}

/// How a process uses what was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    /// What it does.
    pub how: How,
    /// With what.
    pub path: PathBuf,
    /// The same from the folder that was asked about; empty for that itself.
    pub below: PathBuf,
}

impl Hold {
    /// "has beach.jpg open", "working in it".
    pub fn text(&self) -> String {
        let what = if self.below.as_os_str().is_empty() {
            "it".into()
        } else {
            maia_base::names::shown(&self.below)
        };
        match self.how {
            How::Open => format!("has {what} open"),
            How::Inside => format!("working in {what}"),
            How::Runs => format!("running {what}"),
        }
    }
}

impl Process {
    /// The process numbered `pid` as it is now; `None` when there is none, or only what is left
    /// of one that ended.
    pub fn read(pid: u32) -> Option<Self> {
        programs::read(pid)
    }

    /// Whether it still runs.
    pub fn is_alive(&self) -> bool {
        Self::read(self.pid).is_some_and(|now| now.start == self.start)
    }

    /// Asks it to end, or with `force` ends it, and waits as long as `patience` for that. True
    /// when it is gone. A process that got its number meanwhile is left alone, as is Maia.
    pub(crate) fn stop(&self, force: bool, patience: Duration) -> bool {
        self.pid != std::process::id() && programs::stop(self, force, patience)
    }
}
