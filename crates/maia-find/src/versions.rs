//! Previous versions: the earlier copies of a file that are in the snapshots of its disk.
//!
//! Snapper keeps them in `.snapshots/<number>/snapshot` of a subvolume. Timeshift keeps them in
//! `timeshift-btrfs/snapshots/<date>/@…` at the top of a btrfs file system or, when it copies
//! files, in `timeshift/snapshots/<date>/localhost` on the disk it copies to. The table of mounts
//! says which subvolume a file is in and where the top of its file system is.
//!
//! A version is a plain file at a path, so it is shown and copied like any other. To put one back
//! is to copy it over the file, or beside it under [`copy_name`].

mod mount;
mod snapshot;

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use maia_base::names::extension_at;
use maia_base::work::{Cancel, CancelOnDrop, start};
use maia_base::{Wake, files, time};

use crate::dupes::find::same_bytes;
pub use mount::Mount;

/// What takes the snapshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper {
    /// Snapper.
    Snapper,
    /// Timeshift.
    Timeshift,
}

impl Keeper {
    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Snapper => "Snapper",
            Self::Timeshift => "Timeshift",
        }
    }
}

/// An earlier copy of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// The copy, in the snapshot.
    pub path: PathBuf,
    /// Its bytes.
    pub size: u64,
    /// When it was last written, in seconds since 1970.
    pub modified: i64,
    /// When the snapshot was taken.
    pub taken: Option<i64>,
    /// What the snapshot says of itself: "timeline", "before update". It may say nothing.
    pub label: String,
    /// What took it.
    pub keeper: Keeper,
}

/// What the snapshots have of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The copies, the newest first, each different from the one before it. The first differs
    /// from the file itself.
    pub versions: Vec<Version>,
    /// Snapshots looked in.
    pub snapshots: usize,
    /// Whose snapshots are there and can only be read by an administrator.
    pub locked: Vec<Keeper>,
}

impl Found {
    fn lock(&mut self, keeper: Keeper) {
        if !self.locked.contains(&keeper) {
            self.locked.push(keeper);
        }
    }

    /// What to say about the snapshots that can't be read.
    pub fn locked_note(&self) -> Option<String> {
        let whose = match self.locked.as_slice() {
            [] => return None,
            [one] => format!("{}'s", one.name()),
            _ => "The".into(),
        };
        Some(format!(
            "{whose} snapshots here can only be read by an administrator."
        ))
    }

    /// What to say in place of the list, when there is nothing in it.
    pub fn empty_note(&self) -> String {
        match self.locked_note() {
            Some(note) => note,
            None if self.snapshots == 0 => {
                "This disk keeps no snapshots of this file's folder.".into()
            }
            None => "The snapshots hold no earlier version of this file.".into(),
        }
    }
}

/// Looks for earlier copies of `file` in the snapshots that `mounts` lead to. It may read files
/// of the same size through to tell whether they differ. Nothing is found once `cancel` is given.
pub fn find(file: &Path, mounts: &[Mount], cancel: &Cancel) -> Found {
    let mut found = Found::default();
    let mut copies = snapshot::copies(file, mounts, &mut found);
    copies.sort_by_key(|copy| std::cmp::Reverse(copy.taken));
    let about = |path: &Path| {
        let about = std::fs::symlink_metadata(path).ok()?;
        Some((about.len(), about.modified().ok()?))
    };
    let mut newer = (file.to_path_buf(), about(file));
    for copy in copies {
        // Every snapshot keeps the time of what it copied: the same size and time is the same
        // file, and only one of the same size and another time has to be read.
        let now = about(&copy.path);
        let same = now == newer.1
            || (now.zip(newer.1)).is_some_and(|(now, newer)| now.0 == newer.0)
                && same_bytes(&copy.path, &newer.0, cancel).unwrap_or(false);
        if cancel.is_cancelled() {
            return Found::default();
        }
        newer = (copy.path.clone(), now);
        if !same {
            found.versions.push(copy);
        }
    }
    found
}

/// The search for the versions of one file. Dropping it ends it.
pub struct Versions {
    found: Option<Found>,
    news: Receiver<Found>,
    _stop: CancelOnDrop,
}

impl Versions {
    /// Starts looking for earlier copies of `file`, by the table of mounts at `table`, which is
    /// [`Mount::TABLE`].
    pub fn start(file: PathBuf, table: PathBuf, wake: Wake) -> Self {
        let (tell, news) = channel();
        let cancel = Cancel::new();
        let until = cancel.clone();
        start("versions", move || {
            let table = files::read_start(&table, Mount::LONGEST);
            let mounts = Mount::table(&table.unwrap_or_default());
            if tell.send(find(&file, &mounts, &until)).is_ok() {
                wake.wake();
            }
        });
        Self {
            found: None,
            news,
            _stop: CancelOnDrop(cancel),
        }
    }

    /// Takes in what was found. True when there is something new.
    pub fn poll(&mut self) -> bool {
        let news = self.news.try_recv().ok();
        let is_new = news.is_some();
        self.found = news.or(self.found.take());
        is_new
    }

    /// What was found, once it looked everywhere.
    pub fn found(&self) -> Option<&Found> {
        self.found.as_ref()
    }
}

/// The name for a copy of an earlier version of `file` beside it: "report (from 2026-10-12).txt".
pub fn copy_name(file: &Path, taken: Option<i64>) -> OsString {
    let day = taken.map_or("a snapshot".into(), |at| time::format(at, "%Y-%m-%d"));
    let name = file.file_name().unwrap_or_default().as_bytes();
    let end = extension_at(name);
    // The dot goes with the extension.
    let end = if end < name.len() { end - 1 } else { end };
    let (stem, extension) = name.split_at_checked(end).unwrap_or((name, b""));
    let from = format!(" (from {day})");
    OsString::from_vec([stem, from.as_bytes(), extension].concat())
}

#[cfg(test)]
mod tests;
