//! The files with which git keeps two of its own from changing the same thing. One that was cut
//! off leaves them there, and nothing can be changed until somebody deletes them. Maia never does
//! so by itself: nobody but the person knows whether another git is still at work.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::time;

use crate::repository::Repository;

/// A git that works on the files or the history has them for less than this, unless it waits for
/// a hook or an editor.
const LONG: Duration = Duration::from_mins(1);

/// A lock that has been there for longer than git usually takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldLock {
    path: PathBuf,
    /// In seconds since 1970.
    since: i64,
}

impl OldLock {
    /// The one that keeps `repository` from being staged and committed.
    pub(crate) fn of(repository: &Repository) -> Option<Self> {
        let notes = repository.git_folder()?;
        ["index.lock", "HEAD.lock"]
            .iter()
            .find_map(|name| Self::at(&notes.join(name)))
    }

    /// The one that a complaint of git names: "Unable to create '/x/.git/index.lock': File
    /// exists."
    pub(crate) fn named_in(complaint: &str) -> Option<Self> {
        let (before, _) = complaint.split_once(".lock': File exists")?;
        let (_, path) = before.rsplit_once("Unable to create '")?;
        Self::at(Path::new(&format!("{path}.lock")))
    }

    fn at(path: &Path) -> Option<Self> {
        let made = fs::symlink_metadata(path).ok()?.modified().ok()?;
        // One from the future is as good as new.
        let is_old = made.elapsed().is_ok_and(|age| age > LONG);
        is_old.then(|| Self {
            path: path.to_owned(),
            since: time::seconds(made),
        })
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What it means and what can be done about it.
    pub fn words(&self) -> String {
        format!(
            "{} is from {}. If no other git is at work here, one that was cut off left it, and \
             nothing can be changed until you delete it.",
            self.path.display(),
            time::ago(self.since, time::now()),
        )
    }
}
