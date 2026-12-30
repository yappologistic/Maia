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

/// Has all that was written to the disk of `to` reach it.
pub(crate) fn flush(to: &Place) -> io::Result<()> {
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
    to.folder().flush()
}

impl Copier<'_> {
    /// What a disk said that did not take what was to be read back from it, since this was asked
    /// last. It says that only once, of whatever was written to it by then.
    pub(crate) fn unflushed(&self) -> Option<String> {
        lock(&self.unflushed).take()
    }

    /// Reads back what was written for `items`. One that comes back different fails, and is taken
    /// away with the others that did.
    pub(super) fn read_back(&self, pieces: &[Piece], items: &[Item]) {
        let whole = |item: &Item| !item.stopped.load(Ordering::Relaxed);
        let written = |item: &Item| whole(item) && !lock(&item.written).is_empty();
        // One flush for all of them: each file's own would wait for the device once a file, and
        // a folder of photos is thousands.
        if let Some((_, piece)) = items.iter().zip(pieces).find(|(item, _)| written(item)) {
            self.state.settling();
            if let Err(error) = flush(&piece.to) {
                *lock(&self.unflushed) = Some(say::error(&error));
                for (item, piece) in items.iter().zip(pieces) {
                    item.fail(Failure::at(
                        piece.from.path(),
                        worded(&error, say::error(&error)),
                    ));
                }
            }
            self.state.working();
        }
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
