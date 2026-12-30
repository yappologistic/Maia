//! Reading copies back: what the disk gives must hash to what went into it.

use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use maia_base::files::from_the_disk;
use maia_base::say;
use maia_base::work::lock;

use super::{Copier, Failure, Item, Piece};
use crate::job::outcome::worded;
use crate::job::state::State;
use crate::place::Place;

/// Read at a time.
const CHUNK: usize = 1 << 20;
/// Where what is read begins in memory.
const PAGE: usize = 4 << 10;

/// A file that was written, and the hash of what went into it.
#[derive(Debug)]
pub(super) struct Written {
    path: PathBuf,
    hash: u64,
}

impl Written {
    pub(super) fn new(path: PathBuf, hash: u64) -> Self {
        Self { path, hash }
    }
}

/// A disk that something was written to.
#[derive(Clone, Debug)]
pub(crate) struct Reached {
    /// `None` where it does not say which it is.
    pub(super) disk: Option<u64>,
    /// A place in a folder there, which was open before anything was written: only so is it told
    /// of every write that failed. `None` for a folder that is not held open for that.
    pub(super) at: Option<Place>,
    /// It says of each file by itself whether it took it.
    pub(super) by_file: bool,
}

/// What disks said when they were waited for.
#[derive(Debug, Default)]
pub(crate) struct Answers {
    /// Those that took all that was written to them.
    took: Vec<u64>,
    /// Those that did not, and why. A disk says that only once, of whichever file it was.
    failed: Vec<(Option<u64>, io::Error)>,
}

impl Answers {
    /// Waits for each disk in `reached` that was not waited for before: one flush is for all that
    /// was written to it by then. Gives back why the first of them did not take everything.
    pub(crate) fn wait(&mut self, reached: &[Reached], state: &State) -> Option<&io::Error> {
        for Reached { disk, at, .. } in reached {
            let Some(at) = at else {
                continue;
            };
            // One that does not say which it is may be any of them, and another one each time.
            if self.failure(*disk).is_some() || disk.is_some_and(|disk| self.took.contains(&disk)) {
                continue;
            }
            state.settling();
            match flush(at) {
                Ok(()) => self.took.extend(*disk),
                Err(error) => self.failed.push((*disk, error)),
            }
        }
        reached.iter().find_map(|it| self.failure(it.disk))
    }

    fn failure(&self, disk: Option<u64>) -> Option<&io::Error> {
        let is_it = |known: Option<u64>| known.is_none() || disk.is_none() || known == disk;
        let failed = self.failed.iter().find(|(known, _)| is_it(*known));
        failed.map(|(_, error)| error)
    }

    /// Has every disk waited for again, for what is written from now on.
    pub(crate) fn ask_again(&mut self) {
        self.took.clear();
    }

    /// Adds the failures that `other` knows of.
    pub(crate) fn heed(&mut self, other: Self) {
        self.failed.extend(other.failed);
    }
}

/// Has all that was written to the disk of `to` reach it.
fn flush(to: &Place) -> io::Result<()> {
    #[cfg(test)]
    if to
        .path()
        .ancestors()
        .any(|folder| folder.ends_with(super::tests::UNFLUSHED))
    {
        return Err(io::Error::other("it was pulled out"));
    }
    #[cfg(test)]
    if let Some(folder) = to
        .path()
        .ancestors()
        .find(|folder| folder.ends_with(super::tests::UNFLUSHED_ONCE))
        && std::fs::create_dir(folder.join("told")).is_ok()
    {
        return Err(io::Error::other("a write failed"));
    }
    #[cfg(test)]
    if let Some(folder) = to
        .path()
        .ancestors()
        .find(|folder| folder.ends_with(super::tests::UNFLUSHED_LATER))
        && std::fs::create_dir(folder.join("asked")).is_err()
    {
        return Err(io::Error::other("it was pulled out"));
    }
    #[cfg(test)]
    if to
        .folder()
        .id()
        .is_ok_and(|id| lock(&super::tests::PULLED_OUT).contains(&id.disk))
    {
        return Err(io::Error::other("it was pulled out"));
    }
    to.folder().flush()
}

impl Copier<'_> {
    /// What the disks said that did not take what was to be read back from them, since this was
    /// asked last. It can be the last word of a disk on what was written to it before, too.
    pub(crate) fn unflushed(&self) -> Answers {
        std::mem::take(&mut lock(&self.unflushed))
    }

    /// Reads back what was written for `items`. One that comes back different fails, and is taken
    /// away with the others that did.
    pub(super) fn read_back(&self, pieces: &[Piece], items: &[Item]) {
        let whole = |item: &Item| !item.stopped.load(Ordering::Relaxed);
        let written = |item: &Item| whole(item) && !lock(&item.written).is_empty();
        // One flush of each disk for all of them: each file's own would wait for the device once a
        // file, and a folder of photos is thousands.
        let mut answers = Answers::default();
        for (item, piece) in items.iter().zip(pieces).filter(|(item, _)| written(item)) {
            if let Some(error) = answers.wait(&lock(&item.reached), self.state) {
                let error = worded(error, say::error(error));
                item.fail(Failure::at(piece.from.path(), error));
            }
        }
        if items.iter().any(|item| !lock(&item.written).is_empty()) {
            self.state.working();
        }
        lock(&self.unflushed).heed(answers);
        for (item, piece) in items.iter().zip(pieces).filter(|(item, _)| whole(item)) {
            if let Err(error) = self.read_item(item) {
                item.fail(Failure::at(piece.from.path(), error));
            }
        }
    }

    fn read_item(&self, item: &Item) -> io::Result<()> {
        let mut different = Vec::new();
        let written = std::mem::take(&mut *lock(&item.written));
        for file in &written {
            if self.hash_of(file)? != file.hash {
                different.push(&file.path);
            }
        }
        let text = match different.as_slice() {
            [] => return Ok(()),
            _ if written.len() == 1 => {
                "the copy read back from the disk differently, so it was removed".to_owned()
            }
            [one] => format!(
                "the copy of {} read back from the disk differently, so all of it was removed",
                crate::job::name_of(one)
            ),
            several => format!(
                "{} copied files read back from the disk differently, so all of it was removed",
                several.len()
            ),
        };
        Err(io::Error::new(io::ErrorKind::InvalidData, text))
    }

    fn hash_of(&self, file: &Written) -> io::Result<u64> {
        let Some(keys) = &self.keys else {
            return Ok(file.hash);
        };
        let name = crate::job::name_of(&file.path);
        self.state.current(format!("Checking {name}"));
        let mut open = from_the_disk(&file.path)?;
        // Asked for more at its end, a disk that is read past the memory finds the place odd.
        let mut left = open.metadata()?.len();
        let mut hash = keys.build_hasher();
        // Some disks give their bytes only to whole pages when nothing is kept in memory.
        let mut room = vec![0; CHUNK + PAGE];
        let start = room.as_ptr().align_offset(PAGE);
        let bytes = room.get_mut(start..start + CHUNK).unwrap_or_default();
        while left > 0 {
            self.state.check()?;
            let n = match open.read(bytes) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            hash.write(bytes.get(..n).unwrap_or_default());
            self.state.add_bytes(n as u64);
            left = left.saturating_sub(n as u64);
        }
        Ok(hash.finish())
    }
}
