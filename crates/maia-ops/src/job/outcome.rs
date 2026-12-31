//! What a job leaves behind: what changed for the listings, what went wrong, and what Undo needs.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::is_in_use;
use maia_base::names::shown;
use maia_base::{say, the_bin};

use crate::permissions::Permitted;
use crate::trash::NoTrash;
use crate::undo::{Emptied, Made, Record};

/// The problems, and the remarks, kept word for word. Of a folder of a million unreadable files
/// nobody reads more.
const MOST_PROBLEMS: usize = 500;

/// Why something was refused, where the person can do something about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It takes rights the person does not have; an administrator does.
    Denied,
    /// Another program uses it.
    Busy,
    /// Anything else; the text says it.
    Other,
}

/// One thing that went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What it happened to.
    pub path: PathBuf,
    /// Which of the things the job was given that belongs to.
    pub item: PathBuf,
    /// What happened, in words.
    pub text: String,
    /// What can be offered.
    pub reason: Reason,
}

impl Problem {
    pub(crate) fn new(item: &Path, path: &Path, error: &io::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            item: item.to_path_buf(),
            text: say::error(error),
            reason: reason(error),
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", shown(&self.path), self.text)
    }
}

/// What there is to know about something though nothing went wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// It took the place of another, which was deleted: its disk can have no trash.
    NotKept,
    /// It was to go, but is what was just copied: its disk takes both names for one.
    Arrived,
    /// It was to go, but stays, as not everything that was to come arrived.
    Stayed,
    /// It is not in the archive that was made, or only its name is.
    LeftOut,
    /// It has another name where it went: something that came there with the same job had its own
    /// already, or one that the disk takes for the same.
    Renamed,
}

impl Note {
    /// Every one, the gravest first.
    pub(crate) const ALL: [Self; 5] = [
        Self::NotKept,
        Self::Stayed,
        Self::LeftOut,
        Self::Renamed,
        Self::Arrived,
    ];
}

/// Something a job that did what it was asked to has to tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark {
    /// What it is about.
    pub path: PathBuf,
    /// What there is to know.
    pub what: Note,
}

impl std::fmt::Display for Remark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.what {
            Note::NotKept => concat!(
                "what it replaced was not kept, as ",
                the_bin!(),
                " takes nothing from its disk"
            ),
            Note::Arrived => {
                "it was kept, as it is the file that was just copied: its disk takes capital and \
                 small letters for the same"
            }
            Note::Renamed => {
                "it got another name there, as something that came with it had this one already"
            }
            Note::Stayed => "it was kept, as not everything could be copied",
            Note::LeftOut => {
                "it was left out, as it is a pipe, a socket or a device, which the archive can't \
                 hold"
            }
        };
        write!(f, "{}: {what}", shown(&self.path))
    }
}

/// A read-only disk is no lack of rights: an administrator cannot write there either.
fn reason(error: &io::Error) -> Reason {
    if is_in_use(error) {
        Reason::Busy
    } else if error.kind() == io::ErrorKind::PermissionDenied {
        Reason::Denied
    } else {
        Reason::Other
    }
}

/// An error in words of our own that keeps what kind of error it was.
pub(crate) fn worded(error: &io::Error, text: String) -> io::Error {
    let kind = match reason(error) {
        Reason::Denied => io::ErrorKind::PermissionDenied,
        _ => error.kind(),
    };
    io::Error::new(kind, text)
}

/// What a job changed, for every listing that shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    /// Folders things arrived in.
    pub arrived: Vec<PathBuf>,
    /// Folders things left.
    pub left: Vec<PathBuf>,
    /// Paths no longer where they were.
    pub gone: Vec<PathBuf>,
}

impl Changed {
    /// Every folder whose contents changed, each once.
    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        let left = self.left.iter().filter(|at| !self.arrived.contains(at));
        self.arrived.iter().chain(left).map(PathBuf::as_path)
    }

    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.arrived.is_empty() && self.left.is_empty()
    }

    /// Leaves each folder once.
    pub(crate) fn tidy(&mut self) {
        each_once(&mut self.arrived);
        each_once(&mut self.left);
    }

    /// `path` came into its folder.
    pub(crate) fn came(&mut self, path: &Path) {
        if let Some(folder) = path.parent() {
            note(&mut self.arrived, folder);
        }
    }

    /// `path` left its folder.
    pub(crate) fn went(&mut self, path: &Path) {
        if let Some(folder) = path.parent() {
            note(&mut self.left, folder);
        }
        self.gone.push(path.to_path_buf());
    }
}

/// Adds `folder` unless the one before is the same, as it most often is.
fn note(folders: &mut Vec<PathBuf>, folder: &Path) {
    if folders.last().is_none_or(|last| last != folder) {
        folders.push(folder.to_path_buf());
    }
}

fn each_once(folders: &mut Vec<PathBuf>) {
    let mut seen = HashSet::new();
    folders.retain(|folder| seen.insert(folder.clone()));
}

/// An archive that wants a password before the job can be done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locked {
    /// The archive.
    pub archive: PathBuf,
    /// A password was tried and is not the right one.
    pub wrong: bool,
}

/// How a job ended.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// The person cancelled it. What was whole by then stays, and is in the rest of this.
    pub cancelled: bool,
    /// What went wrong, the first few hundred of it.
    pub problems: Vec<Problem>,
    /// Problems beyond those.
    pub more_problems: usize,
    /// What the person has to know though it did not go wrong, the first few hundred of it.
    pub remarks: Vec<Remark>,
    /// Remarks beyond those.
    pub more_remarks: usize,
    /// What the listings have to look at again.
    pub changed: Changed,
    /// What came into being or moved, under its new path, to be selected.
    pub made: Vec<PathBuf>,
    /// For [`Stack::record`](crate::undo::Stack::record): what Undo or Redo gets from it.
    pub record: Option<Record>,
    /// Asked for before the job can be done; it is then started again.
    pub locked: Option<Locked>,
    /// Where what it replaces would be gone for good. The person has to be told of that before it is
    /// done; it is then [started again](super::Engine::start_told).
    pub unkept: NoTrash,
}

impl Outcome {
    /// Whether all of it was done.
    pub fn is_ok(&self) -> bool {
        !self.cancelled && self.problems.is_empty()
    }

    /// Which of the things the job was given were refused for `reason`, to be offered again as
    /// administrator or with the programs that hold them.
    pub fn refused(&self, reason: Reason) -> Vec<&Path> {
        let refused = self.problems.iter().filter(|p| p.reason == reason);
        let mut items: Vec<&Path> = refused.map(|problem| problem.item.as_path()).collect();
        items.dedup();
        items
    }
}

/// What a job writes down as it goes, by any of its threads.
#[derive(Debug, Default)]
pub(crate) struct Ledger {
    pub(crate) problems: Vec<Problem>,
    pub(crate) more_problems: usize,
    pub(crate) remarks: Vec<Remark>,
    pub(crate) more_remarks: usize,
    /// From where to where.
    pub(crate) pairs: Vec<(PathBuf, PathBuf)>,
    /// How copies looked when they came there. Somebody may work on them while others follow.
    pub(crate) left: Made,
    /// What those replaced, now in the trash.
    pub(crate) replaced: Vec<PathBuf>,
    /// Folders whose things all went into another, so that they went too.
    pub(crate) emptied: Vec<Emptied>,
    /// Folders made for them, outermost first.
    pub(crate) folders: Vec<PathBuf>,
    /// No longer where it was, and not in `pairs`.
    pub(crate) gone: Vec<PathBuf>,
    /// Back from the trash.
    pub(crate) restored: Vec<PathBuf>,
    /// Copies whose original could not go, so that both are there.
    pub(crate) left_both: Vec<PathBuf>,
    /// Changed where they are.
    pub(crate) touched: Vec<PathBuf>,
    /// What may be done with these changed.
    pub(crate) rights: Vec<Permitted>,
    /// What was made in the place of others.
    pub(crate) renewed: Made,
    /// Some of those that the last job had made, with the originals in the trash.
    pub(crate) renewed_ours: bool,
    pub(crate) locked: Option<Locked>,
}

impl Ledger {
    pub(crate) fn problem(&mut self, problem: Problem) {
        if self.problems.len() < MOST_PROBLEMS {
            self.problems.push(problem);
        } else {
            self.more_problems += 1;
        }
    }

    pub(crate) fn remark(&mut self, remark: Remark) {
        if self.remarks.len() < MOST_PROBLEMS {
            self.remarks.push(remark);
        } else {
            self.more_remarks += 1;
        }
    }
}
