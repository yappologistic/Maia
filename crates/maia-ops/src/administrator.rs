//! The same change with an administrator's rights, for what the person may not do as themselves.
//! Only some systems have a way to that; [`can::ADMINISTRATOR`](maia_base::can::ADMINISTRATOR)
//! says which.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::meant::Meant;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use crate::job::{Label, Verb, name_of};
use crate::place::Place;
use crate::sys::administrator as system;

/// What is done as administrator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Errand {
    /// Copies things into a folder.
    Copy(Vec<PathBuf>, PathBuf),
    /// Moves things into a folder.
    Move(Vec<PathBuf>, PathBuf),
    /// Deletes things for good, each only while it is what the person was asked about.
    Delete(Vec<Meant>),
    /// Makes this folder.
    NewFolder(PathBuf),
    /// Makes this empty file.
    NewFile(PathBuf),
    /// Gives something another name in its folder.
    Rename(PathBuf, PathBuf),
    /// Changes who owns things and what may be done with them, see
    /// [`permissions::Change`](crate::permissions::Change).
    Permissions {
        /// Of what.
        paths: Vec<PathBuf>,
        /// A new owner and group as `chown` takes them: "ann:staff", ":staff".
        owner: Option<String>,
        /// What `chmod` turns on and off: "u+rwX,g-w".
        mode: Option<String>,
        /// All that is inside as well.
        deep: bool,
    },
}

/// What the person is told before things are copied: whose they will be, and what becomes of what
/// is there under the same name.
pub const COPIED: &str = system::COPIED;
/// The same before they are moved.
pub const MOVED: &str = system::MOVED;

/// Whether it can be offered.
pub fn available(tools: &Tools) -> bool {
    system::available(tools)
}

impl Errand {
    /// What it does, for the person.
    pub(crate) fn label(&self) -> Label {
        let verb = match self {
            Self::Copy(..) => Verb::Copy,
            Self::Move(..) => Verb::Move,
            Self::Delete(_) => Verb::Delete,
            Self::NewFolder(_) | Self::NewFile(_) => Verb::Create,
            Self::Rename(..) => Verb::Rename,
            Self::Permissions { .. } => {
                return Label::new(Verb::Change, format!("permissions of {}", self.what()));
            }
        };
        Label::new(verb, self.what())
    }

    /// What it is about, for a label: "3 items as administrator".
    pub(crate) fn what(&self) -> String {
        let what = match self {
            Self::Copy(paths, _) | Self::Move(paths, _) | Self::Permissions { paths, .. } => {
                crate::job::named(paths)
            }
            Self::Delete(things) => crate::job::named(things),
            Self::NewFolder(path) | Self::NewFile(path) => name_of(path),
            Self::Rename(from, to) => format!("{} to {}", name_of(from), name_of(to)),
        };
        format!("{what} as administrator")
    }

    /// The same, about what is there now: for when the person is asked whether to do it. This looks
    /// at the disk, so it is for a worker.
    #[must_use]
    pub fn as_seen_now(self) -> Self {
        match self {
            Self::Delete(things) => Self::Delete(things.into_iter().map(Meant::again).collect()),
            other => other,
        }
    }

    /// What will not be where it was.
    fn going(&self) -> Vec<&Path> {
        match self {
            Self::Move(paths, _) => paths.iter().map(PathBuf::as_path).collect(),
            Self::Delete(things) => things.iter().map(Meant::path).collect(),
            Self::Rename(from, _) => vec![from],
            _ => Vec::new(),
        }
    }

    /// Whether it may be done: nothing goes that the computer needs, and what is deleted is still
    /// what the person was asked about.
    pub(crate) fn check(&self) -> io::Result<()> {
        for path in self.going() {
            // What only an administrator can see is not one of those.
            if let Ok(about) = Place::new(path).and_then(|at| at.look()) {
                about.may_go()?;
            }
        }
        if let Self::Delete(things) = self {
            things.iter().try_for_each(Meant::check)?;
        }
        Ok(())
    }

    pub(crate) fn run(&self, tools: &Tools, cancel: &Cancel) -> io::Result<()> {
        self.check()?;
        system::carry_out(self, tools, cancel)
    }
}
