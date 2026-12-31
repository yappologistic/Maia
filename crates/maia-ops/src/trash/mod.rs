//! The trash that each person has on this system, shared with every other program: things put
//! in, listed, put back and deleted for good. How a system keeps it is told in
//! [`sys::trash`](crate::sys::trash).

mod index;
mod missing;
#[cfg(test)]
pub(crate) mod tests;
mod went;

use std::io;
use std::path::{Path, PathBuf};

use maia_base::the_bin;

use crate::landing::{self, Old};
use crate::place::Place;
use crate::remove;
pub(crate) use crate::sys::trash::AT_ONCE;
use crate::sys::trash::{self as system, Bins, Kept};
pub(crate) use index::{Index, real};
pub use missing::NoTrash;
use went::Went;

/// Something in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where it is now.
    pub file: PathBuf,
    /// Where it was.
    pub original: PathBuf,
    /// When it was thrown away, in seconds since 1970. Not every program writes a date that can
    /// be read.
    pub deleted: Option<i64>,
}

/// Said of what was in the trash once.
pub(crate) fn gone() -> io::Error {
    let text = concat!("it is not in ", the_bin!(), " any more");
    io::Error::new(io::ErrorKind::NotFound, text)
}

/// Every trash of one person, one for each disk. Clones are the same.
#[derive(Clone, Debug)]
pub struct Trash {
    bins: Bins,
    went: Went,
}

/// Puts things in the trash.
pub(crate) struct Throwing<'a> {
    into: system::Throwing<'a>,
    went: &'a Went,
}

impl Throwing<'_> {
    /// As [`Trash::put`].
    pub(crate) fn put(&mut self, path: &Path) -> io::Result<Item> {
        let item = self.into.put(path)?;
        self.went.note(&item);
        Ok(item)
    }

    /// The same with several, [`AT_ONCE`] at most, and an answer for each.
    pub(crate) fn put_all(&mut self, paths: &[impl AsRef<Path>]) -> Vec<io::Result<Item>> {
        let thrown = self.into.put_all(paths);
        for item in thrown.iter().flatten() {
            self.went.note(item);
        }
        thrown
    }
}

impl Trash {
    /// The person's own.
    pub fn system() -> Self {
        Self::of(Bins::system())
    }

    /// A trash at `home` for everything but what is below one of `disks`, which are treated as
    /// disks of their own. For tests, which must not touch the person's.
    pub fn at(home: &Path, disks: &[PathBuf]) -> Self {
        Self::of(Bins::at(home, disks, &[]))
    }

    /// The same, for tests, where what is below one of `disks` is on a disk that can have none.
    pub fn missing_at(home: &Path, disks: &[PathBuf]) -> Self {
        Self::of(Bins::at(home, disks, disks))
    }

    fn of(bins: Bins) -> Self {
        Self {
            bins,
            went: Went::default(),
        }
    }

    /// Puts `path` in the trash. A link goes itself, not what it points to; those on the way to
    /// it are followed, and the item says where it really was.
    ///
    /// The error is of kind `Unsupported` when there can be no trash on its disk, and only then.
    pub fn put(&self, path: &Path) -> io::Result<Item> {
        let item = self.throwing().put(path);
        self.let_go();
        item
    }

    /// Puts the file at `at` in the trash as what was at `original` until a moment ago: that is
    /// where it is put back to. For a file that a newer one took the place of.
    pub fn put_named(&self, at: &Path, original: &Path) -> io::Result<Item> {
        let item = self.put_as(&Place::new(at)?, Some(original));
        self.let_go();
        item
    }

    /// Puts what is at `at` in the trash; it was called `original` until a moment ago.
    pub(crate) fn put_as(&self, at: &Place, original: Option<&Path>) -> io::Result<Item> {
        let item = self.bins.put_as(at, original)?;
        self.went.note(&item);
        Ok(item)
    }

    /// For putting many things in the trash one after the other.
    pub(crate) fn throwing(&self) -> Throwing<'_> {
        Throwing {
            into: self.bins.throwing(),
            went: &self.went,
        }
    }

    /// Lets go of what is held open for the next thing to throw away: a disk on which something
    /// is open cannot be unmounted. A job that uses it meanwhile keeps it until its end.
    pub(crate) fn let_go(&self) {
        self.bins.let_go();
    }

    /// Where the person's trash is seen: the folder with its things or, where
    /// [`TRASH`](maia_base::can::TRASH) says that it can't be listed, what stands for it. The system
    /// shows that.
    pub fn front(&self) -> PathBuf {
        self.bins.front()
    }

    /// The folder with the things of a trash that `path` is in, or is. Told by the names alone.
    pub fn around<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.ancestors()
            .find(|above| self.bins.has_things_in(above))
    }

    /// Whether `path` stands for the trashes of all disks together. There is no such folder: what it
    /// shows is read from [`folders`](Self::folders), and things there have other names than they
    /// had.
    pub fn is_gathered(&self, path: &Path) -> bool {
        self.bins.is_gathered(path)
    }

    /// The place that shows what is in the trash folder `path`, where that is another than itself.
    pub fn gathered_for(&self, path: &Path) -> Option<PathBuf> {
        let front = self.front();
        (path != front && self.is_gathered(&front) && self.bins.is_trash(path)).then_some(front)
    }

    /// Whether `path` is a trash or in one, by the names alone. Things go there by being thrown
    /// away, which keeps where they came from.
    pub fn holds(&self, path: &Path) -> bool {
        path.ancestors().any(|above| self.bins.is_trash(above))
    }

    /// The trash folders there are, the one for the disk of the home folder first.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.bins.folders()
    }

    /// Everything in every trash. It reads a small file for each: for a worker.
    pub fn list(&self) -> Vec<Item> {
        let folders = self.folders();
        folders
            .iter()
            .flat_map(|folder| self.bins.list_in(folder))
            .collect()
    }

    /// What is in the trash that has its things in `folder`, which [`around`](Self::around) tells.
    pub fn list_around(&self, folder: &Path) -> Vec<Item> {
        self.bins.list_around(folder)
    }

    /// `item` as it lies in the trash, and what the trash knows of it. An error when it left:
    /// something thrown away since may have its name there.
    pub(crate) fn find(&self, item: &Item) -> io::Result<Kept> {
        match self.bins.find(&item.file) {
            Ok((kept, deleted)) if deleted == item.deleted => Ok(kept),
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Err(gone()),
        }
    }

    /// Puts `item` back where it was. Refused when something else is there by now.
    pub fn restore(&self, item: &Item) -> io::Result<()> {
        self.restore_as(item, &item.original)
    }

    /// Puts `item` back at `to`: its own place, or another name. Its folder is made again when it
    /// is gone. Refused when something is there.
    pub fn restore_as(&self, item: &Item, to: &Path) -> io::Result<()> {
        let kept = self.find(item)?;
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let times = index::times(&self.went, item);
        kept.at.move_to(&Place::new(to)?)?;
        // It is back; what is left of what the trash knew only points at nothing.
        let _ = kept.forget();
        self.went.left(item, times, &real(to));
        Ok(())
    }

    /// Has `item` change places with what is at its own, which goes to the trash.
    pub(crate) fn exchange(&self, item: &Item, path: &Path) -> io::Result<()> {
        let (kept, target) = (self.find(item)?, Place::new(path)?);
        let times = index::times(&self.went, item);
        let old = landing::over(&kept.at, &target, self, &NoTrash::default())?;
        // It has left the trash, whose new entry is the other version.
        let _ = kept.forget();
        self.went.left(item, times, &real(path));
        match old {
            Old::Trashed(_) => Ok(()),
            Old::Gone | Old::Ours | Old::None => Err(io::Error::other(
                "it is back, but the newer one could not be kept",
            )),
        }
    }

    /// Deletes `item` for good.
    pub fn purge(&self, item: &Item) -> io::Result<()> {
        let kept = self.find(item)?;
        if kept.at.taken() {
            remove::ours(&kept.at)?;
        }
        kept.forget()
    }

    /// Deletes for good what was thrown away before `cutoff`, and says how many things that were.
    /// What has no date that can be read stays.
    pub fn empty_older(&self, cutoff: i64) -> usize {
        let old = |item: &Item| item.deleted.is_some_and(|deleted| deleted < cutoff);
        let items = self.list().into_iter().filter(old);
        let gone = items.filter(|item| self.purge(item).is_ok()).count();
        if gone > 0 {
            self.tell();
        }
        gone
    }

    /// Has the system look at its trash again, once things were taken out of it here.
    pub(crate) fn tell(&self) {
        self.bins.tell();
    }

    /// The trash by where things were, for looking up many.
    pub(crate) fn index(&self) -> Index {
        Index::new(self.list(), &self.went)
    }
}
