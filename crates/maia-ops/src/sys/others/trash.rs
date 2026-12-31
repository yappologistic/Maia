//! The Recycle Bin and the Trash. Only the system puts things there; where they came from is in the
//! [`Notes`] on them, which are the system's own on Windows and ours on macOS.
//!
//! A trash for tests is a folder of theirs. Things are moved there by us, and all the rest is
//! done as in the real one.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::own::trash;
use maia_base::{files, say, time};

use super::super::system::notes::{Notes, name_in_bin};
use crate::landing;
use crate::place::Place;
use crate::trash::{Item, real as real_of};

/// How many things are best put in at a time: the system takes a while for each call, and hardly
/// longer for many things. More than this gain nothing on Windows, and nobody can stop in between.
pub(crate) const AT_ONCE: usize = 256;

/// Every trash of one person, one for each disk.
#[derive(Clone, Debug)]
pub(crate) struct Bins {
    notes: Notes,
    /// The folders that stand for the system's, in tests.
    folders: Option<Arc<Folders>>,
}

#[derive(Debug)]
struct Folders {
    home: PathBuf,
    /// Each has a trash of its own, for what is below it.
    disks: Vec<PathBuf>,
    /// Those of them that can have none.
    barren: Vec<PathBuf>,
}

impl Bins {
    /// The person's own.
    pub(crate) fn system() -> Self {
        Self {
            notes: Notes::system(),
            folders: None,
        }
    }

    /// A trash at `home` for everything but what is below one of `disks`, which are treated as
    /// disks of their own; those that are `barren` can have none. For tests, which must not touch the
    /// person's.
    pub(crate) fn at(home: &Path, disks: &[PathBuf], barren: &[PathBuf]) -> Self {
        Self {
            notes: Notes::beside(home),
            folders: Some(Arc::new(Folders {
                home: home.to_owned(),
                disks: disks.to_owned(),
                barren: barren.to_owned(),
            })),
        }
    }

    /// Nothing is held open between two things here.
    #[expect(clippy::unused_self, reason = "on Linux folders are")]
    pub(crate) fn let_go(&self) {}

    /// For putting many things in the trash.
    pub(crate) fn throwing(&self) -> Throwing<'_> {
        Throwing(self)
    }

    /// Puts what is at `at` in the trash; it was called `original` until a moment ago.
    pub(crate) fn put_as(&self, at: &Place, original: Option<&Path>) -> io::Result<Item> {
        at.look()?.may_go()?;
        let path = path_to(at)?;
        let Some(original) = original else {
            return self.put(&path, None);
        };
        let original = real_of(original);
        // The system shows it by the name that it has now, which is one of ours and hidden. It
        // is one that is seen from here on, should it not get there and not back either.
        let name = original.file_name().unwrap_or(at.name());
        let seen = landing::beside(at, at, name)?;
        let done = self.put(&real_of(&seen.path()), Some(&original));
        if done.is_err() && seen.taken() {
            seen.move_to(at)?;
        }
        done
    }

    /// Whether there can be no trash for what is in `folder`, whose path has no links.
    pub(crate) fn is_missing(&self, folder: &Path) -> bool {
        match &self.folders {
            None => trash::is_missing(folder),
            Some(folders) => folders
                .disk_of(folder)
                .is_some_and(|it| folders.barren.contains(it)),
        }
    }

    fn put(&self, path: &Path, original: Option<&Path>) -> io::Result<Item> {
        let mut done = self.put_all(&[(path.to_owned(), original)]);
        let nothing = || Err(io::ErrorKind::NotFound.into());
        done.pop().unwrap_or_else(nothing)
    }

    /// Puts all of `things` in the trash, each at its path with the links followed. One that was
    /// called otherwise before comes with that path.
    fn put_all(&self, things: &[(PathBuf, Option<&Path>)]) -> Vec<io::Result<Item>> {
        let paths: Vec<PathBuf> = things.iter().map(|(path, _)| path.clone()).collect();
        let now = time::now();
        let thrown = match &self.folders {
            None => trash::throw(&paths),
            Some(folders) => paths.iter().map(|path| folders.throw(path)).collect(),
        };
        let one = |(thrown, (path, original)): (io::Result<_>, &(PathBuf, Option<&Path>))| {
            let mut item = Item {
                file: thrown?,
                original: original.unwrap_or(path).to_owned(),
                deleted: Some(now),
            };
            // The system noted what it did itself, and nothing else.
            let is_noted = self.folders.is_none() && original.is_none();
            // Without a note it cannot be put back from here, and is in the trash all the same.
            let _ = self.notes.add(&item, is_noted);
            // The system looked at the clock itself, and it is known by that moment.
            if let Some(noted) = self.notes.on(&item.file) {
                item.deleted = noted.deleted;
            }
            Ok(item)
        };
        thrown.into_iter().zip(things).map(one).collect()
    }

    /// Whether `path` stands for every trash there is, whose things are read from the folders of
    /// each.
    pub(crate) fn is_gathered(&self, path: &Path) -> bool {
        Notes::GATHERS && path == self.front()
    }

    /// Tells the system that things have left the trash.
    pub(crate) fn tell(&self) {
        if self.folders.is_none() {
            trash::tell();
        }
    }

    /// What stands for the person's own, which the system shows.
    pub(crate) fn front(&self) -> PathBuf {
        match &self.folders {
            None => self.notes.front(),
            Some(own) => own.home.clone(),
        }
    }

    /// Whether what `folder` has in it was thrown away.
    pub(crate) fn has_things_in(&self, folder: &Path) -> bool {
        self.is_trash(folder)
    }

    /// Whether `folder` is a trash.
    pub(crate) fn is_trash(&self, folder: &Path) -> bool {
        let is_of_test = |own: &Arc<Folders>| own.disks.iter().any(|disk| bin_on(disk) == folder);
        folder == self.front()
            || self.notes.are_on(folder)
            || self.folders.as_ref().is_some_and(is_of_test)
    }

    /// The trash folders there are.
    pub(crate) fn folders(&self) -> Vec<PathBuf> {
        match &self.folders {
            None => self.notes.folders(),
            Some(own) => {
                let disks = own.disks.iter().map(|disk| bin_on(disk));
                let there = disks.filter(|bin| bin.is_dir());
                std::iter::once(own.home.clone()).chain(there).collect()
            }
        }
    }

    /// What is in the trash that has its things in `folder`.
    pub(crate) fn list_around(&self, folder: &Path) -> Vec<Item> {
        if self.is_gathered(folder) {
            let all = self.folders();
            return all.iter().flat_map(|one| self.list_in(one)).collect();
        }
        self.list_in(folder)
    }

    /// What is in the trash folder at `folder`, one of [`folders`](Self::folders).
    pub(crate) fn list_in(&self, folder: &Path) -> Vec<Item> {
        self.notes.list_in(folder)
    }

    /// What is at `file` in a trash, and when it was thrown away.
    pub(crate) fn find(&self, file: &Path) -> io::Result<(Kept, Option<i64>)> {
        let noted = self.notes.on(file).ok_or(io::ErrorKind::NotFound)?;
        let kept = Kept {
            at: Place::new(file)?,
            notes: self.notes.clone(),
        };
        Ok((kept, noted.deleted))
    }
}

/// The path of what is at `place`, for the system, which takes nothing else. The folder may be
/// somewhere else since it was opened, and what is there now is not what is meant.
fn path_to(place: &Place) -> io::Result<PathBuf> {
    let path = real_of(&place.path());
    let here = place.look()?;
    let there = Place::new(&path).and_then(|at| at.look());
    // Some disks give a file another number each time it is looked at.
    let is_it = there.is_ok_and(|there| {
        there.id == here.id
            || (there.kind, there.size, there.modified) == (here.kind, here.size, here.modified)
    });
    if is_it {
        return Ok(path);
    }
    let text = "it was left alone, as the folder it is in was moved or replaced meanwhile";
    Err(io::Error::other(text))
}

/// The trash of a test on the disk whose highest folder is `disk`.
fn bin_on(disk: &Path) -> PathBuf {
    disk.join(".Trashes")
}

impl Folders {
    /// The disk that `path` is on, none for the one with the home trash.
    fn disk_of(&self, path: &Path) -> Option<&PathBuf> {
        let within = self.disks.iter().filter(|disk| path.starts_with(disk));
        within.max_by_key(|disk| disk.as_os_str().len())
    }

    /// Does what the system would with what is at `path`.
    fn throw(&self, path: &Path) -> io::Result<PathBuf> {
        let disk = self.disk_of(path);
        if disk.is_some_and(|disk| self.barren.contains(disk)) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let bin = disk.map_or_else(|| self.home.clone(), |disk| bin_on(disk));
        let out_of_order = |error: io::Error| {
            let why = say::error(&error);
            io::Error::other(format!("the trash of its disk can't be used ({why})"))
        };
        #[cfg(test)]
        crate::trash::tests::refuse(disk.unwrap_or(&self.home)).map_err(out_of_order)?;
        files::private_folder(&bin).map_err(out_of_order)?;
        let at = Place::new(path)?;
        let into = Place::new(&bin.join("x")).map_err(out_of_order)?;
        for number in 1.. {
            let to = into.beside(name_in_bin(at.name(), number));
            match at.move_to(&to) {
                Ok(()) => return Ok(to.path()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                    return Err(out_of_order(error));
                }
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

/// Something in a trash, as it lies there.
pub(crate) struct Kept {
    pub(crate) at: Place,
    notes: Notes,
}

impl Kept {
    /// Takes away what the trash knows of it, once it is gone.
    pub(crate) fn forget(self) -> io::Result<()> {
        self.notes.forget(self.at.folder(), self.at.name())
    }
}

/// Puts things in the trash.
pub(crate) struct Throwing<'a>(&'a Bins);

impl Throwing<'_> {
    /// As [`Trash::put`](crate::Trash::put).
    pub(crate) fn put(&mut self, path: &Path) -> io::Result<Item> {
        let nothing = || Err(io::ErrorKind::NotFound.into());
        self.put_all(&[path]).pop().unwrap_or_else(nothing)
    }

    /// The same with several, [`AT_ONCE`] at most, and an answer for each.
    pub(crate) fn put_all(&mut self, paths: &[impl AsRef<Path>]) -> Vec<io::Result<Item>> {
        let ready = |path: &Path| {
            let path = if path.is_absolute() {
                // As it is: Windows would take a dot off the end of a name, and so give the path of
                // another file.
                path.to_owned()
            } else {
                std::path::absolute(path)?
            };
            Place::new(&path)?.look()?.may_go()?;
            Ok((real_of(&path), None))
        };
        let looked: Vec<io::Result<_>> = paths.iter().map(|path| ready(path.as_ref())).collect();
        let going: Vec<_> = looked.iter().flatten().cloned().collect();
        let mut thrown = self.0.put_all(&going).into_iter();
        let nothing = || Err(io::ErrorKind::NotFound.into());
        let one =
            |looked: io::Result<_>| looked.and_then(|_| thrown.next().unwrap_or_else(nothing));
        looked.into_iter().map(one).collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use maia_base::Wake;
    use maia_base::tool::Tools;

    use super::*;
    use crate::Trash;
    use crate::fixture::Fixture;
    use crate::job::{Engine, Task};
    use crate::undo::Stack;

    /// With the trash of this very computer, so only where that is thrown away afterwards.
    #[test]
    fn the_real_trash_takes_things_and_undo_brings_them_back() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        let f = Fixture::new("real-trash");
        let trash = Trash::system();
        let engine = Engine::new(trash.clone(), Tools::system(), Wake::none());
        let paths = vec![f.write("one.txt", "one"), f.write("box/two.txt", "two")];
        let before = f.tree();
        let thrown = engine.start(Task::Trash(paths.clone()), false).wait();
        assert!(thrown.is_ok(), "{:?}", thrown.problems);
        assert_eq!(f.tree(), ["box/"]);
        let listed = trash.list();
        assert!(
            paths
                .iter()
                .all(|path| listed.iter().any(|item| item.original == *path))
        );
        let front = trash.front();
        if trash.is_gathered(&front) {
            let gathered = trash.list_around(&front);
            assert!(listed.iter().all(|item| gathered.contains(item)));
        }
        let mut stack = Stack::default();
        stack.record(thrown.record.unwrap());
        let undo = Task::Undo(stack.undo().unwrap());
        let back = engine.start(undo, false).wait();
        assert!(back.is_ok(), "{:?}", back.problems);
        assert_eq!(f.tree(), before);

        // A folder with what is in it, before and after that.
        let names = ["bag/in/a.txt", "bag/b.txt", "sack/in/a.txt", "sack/b.txt"];
        for name in names {
            f.write(name, name);
        }
        let before = f.tree();
        let all = [
            "bag",
            "bag/b.txt",
            "bag/in",
            "sack/b.txt",
            "sack/in",
            "sack",
        ];
        let all = all.map(|name| f.path(name)).to_vec();
        let mut stack = Stack::default();
        let thrown = engine.start(Task::Trash(all), false).wait();
        assert!(thrown.is_ok(), "{:?}", thrown.problems);
        assert_eq!(f.tree(), ["box/", "box/two.txt: two", "one.txt: one"]);
        stack.record(thrown.record.unwrap());
        let undo = Task::Undo(stack.undo().unwrap());
        let back = engine.start(undo, false).wait();
        assert!(back.is_ok(), "{:?}", back.problems);
        // Nor did another name of one of them come along.
        assert_eq!(f.tree(), before);

        // One that a newer file took the place of goes back to its own name.
        let aside = f.write(".one.txt.old", "old");
        let item = trash.put_named(&aside, &paths[0]).unwrap();
        std::fs::remove_file(&paths[0]).unwrap();
        let listed = trash.list().into_iter().find(|one| one.file == item.file);
        assert_eq!(listed.unwrap().original, paths[0]);
        trash.restore(&item).unwrap();
        assert_eq!(f.read("one.txt"), "old");
        let item = trash.put(&paths[0]).unwrap();
        trash.purge(&item).unwrap();
        assert!(trash.list().iter().all(|one| one.file != item.file));
    }

    #[test]
    fn nothing_else_is_thrown_away_when_the_folder_is_somewhere_else_by_now() {
        if cfg!(windows) {
            // A folder that is held stays where it is there.
            return;
        }
        let f = Fixture::new("elsewhere-by-now");
        f.write("box/a.txt", "meant");
        let at = f.place("box/a.txt");
        std::fs::rename(f.path("box"), f.path("moved")).unwrap();
        for other in [None, Some("another")] {
            if let Some(other) = other {
                f.write("box/a.txt", other);
                f.write("box/a (1).txt", other);
            }
            let before = f.tree();
            for original in [None, Some(f.path("old.txt")), Some(f.path("a.txt"))] {
                let put = f.trash.put_as(&at, original.as_deref());
                assert!(put.unwrap_err().to_string().contains("left alone"));
                assert_eq!(f.tree(), before, "{original:?}");
            }
        }
        assert_eq!(f.trash.list().len(), 0);
        std::fs::remove_dir_all(f.path("box")).unwrap();
        std::fs::rename(f.path("moved"), f.path("box")).unwrap();
        f.trash.put_as(&at, None).unwrap();
        assert_eq!(f.tree(), ["box/"]);
    }

    /// Where the trash is on the disk with the highest folder `top`.
    pub(crate) fn on_disk(top: &Path) -> PathBuf {
        bin_on(top)
    }
}
