//! The same change with an administrator's rights, for what the person may not do as themselves.
//! Only some systems have a way to that; [`can::ADMINISTRATOR`](maia_base::can::ADMINISTRATOR)
//! says which.

use std::io;
use std::path::PathBuf;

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
    /// Deletes things for good.
    Delete(Vec<PathBuf>),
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
            Self::Copy(paths, _)
            | Self::Move(paths, _)
            | Self::Delete(paths)
            | Self::Permissions { paths, .. } => crate::job::named(paths),
            Self::NewFolder(path) | Self::NewFile(path) => name_of(path),
            Self::Rename(from, to) => format!("{} to {}", name_of(from), name_of(to)),
        };
        format!("{what} as administrator")
    }

    /// What will not be where it was.
    fn going(&self) -> &[PathBuf] {
        match self {
            Self::Move(paths, _) | Self::Delete(paths) => paths,
            Self::Rename(from, _) => std::slice::from_ref(from),
            _ => &[],
        }
    }

    pub(crate) fn run(&self, tools: &Tools, cancel: &Cancel) -> io::Result<()> {
        for path in self.going() {
            // What only an administrator can see is not one of those.
            if let Ok(about) = Place::new(path).and_then(|at| at.look()) {
                about.may_go()?;
            }
        }
        system::carry_out(self, tools, cancel)
    }
}
