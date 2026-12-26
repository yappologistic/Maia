//! Why a change was not made, or not to its end.

use std::fmt;
use std::io;

use crate::guard::OwnProgram;

/// Why a change was not made. Some of these are questions to the person rather than errors.
#[derive(Debug)]
pub enum Refused {
    /// The repository's own settings name programs that this would run. Shown to the person and
    /// agreed to, the same change can be made again with this list.
    OwnPrograms(Vec<OwnProgram>),
    /// Both sides have moved on, so a pull has to merge or rebase. Ask which.
    Diverged,
    /// The remote has commits that this branch doesn't. Pull first, or replace them with this.
    Behind(Replace),
    /// It stopped at files that both sides changed. They are to be settled on the page of
    /// changes, and then it is continued, or given up.
    Conflicts,
    /// A branch was kept because its commits are on no other. Hand this back to delete it.
    Unmerged(UnmergedBranch),
    /// Anything else, in plain words.
    Because(io::Error),
}

/// What a push would replace on the remote: a branch as it was when the push was refused. If it
/// has moved on since, it is not replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replace {
    /// The branch on the remote: "origin/main".
    pub(super) upstream: String,
    /// Its name there.
    pub(super) branch: String,
    /// The commit it was on, as last fetched.
    pub(super) at: String,
}

impl Replace {
    /// The branch that would be replaced: "origin/main".
    pub fn upstream(&self) -> &str {
        &self.upstream
    }
}

/// A branch with commits that are on no other, as it was when that was said. If it has moved
/// on since, it is not deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnmergedBranch {
    pub(super) name: String,
    pub(super) at: String,
}

impl UnmergedBranch {
    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The commit it is on, by which its commits can be found again after.
    pub fn at(&self) -> &str {
        &self.at
    }
}

impl Refused {
    /// In plain words.
    pub(crate) fn because(why: impl Into<String>) -> Self {
        Self::Because(io::Error::other(why.into()))
    }
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self::Because(error)
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OwnPrograms(_) => {
                "This repository's own settings run programs that Maia doesn't start unasked"
            }
            Self::Diverged => "Both this branch and the remote's have new commits",
            Self::Behind(_) => "The remote has commits that this branch doesn't",
            Self::Conflicts => "Some files have conflicts to settle",
            Self::Unmerged(branch) => {
                return write!(f, "{} has commits that are on no other branch", branch.name);
            }
            Self::Because(error) => return f.write_str(&maia_base::say::error(error)),
        })
    }
}

impl std::error::Error for Refused {}
