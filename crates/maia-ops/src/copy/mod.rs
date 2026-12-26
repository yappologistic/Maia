//! Copies files and whole folders, several small files at once, all of it relative to open
//! folders: a link put in the way while it runs leads nowhere.
//!
//! A copy is made under the name it is given here, which its caller chose to be a hidden one, and
//! gets its real name only once it is whole (see [`landing`](crate::landing)). Should it fail or
//! be cancelled, everything it made is taken away again and nothing else.

mod attributes;
mod check;
mod content;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashSet;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::File;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use maia_base::say;
use maia_base::work::lock;
use maia_fs::walk::{Names, open_folder};
use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, Stat, fstat, mkdirat, openat, readlinkat, statat, symlinkat,
    utimensat,
};
use rustix::io::Errno;

pub(crate) use attributes::Purpose;
pub use attributes::copy_attributes;
use check::Written;
use content::{Came, Ways};

use crate::archive::free;
use crate::crew::{More, share};
use crate::job::outcome::{Note, worded};
use crate::job::state::State;
use crate::place::Place;
use crate::remove;

/// Files handed to a thread at a time: enough that taking them costs nothing beside copying.
const BATCH: usize = 16;

/// What went wrong, and where.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) path: PathBuf,
    pub(crate) error: io::Error,
}

impl Failure {
    pub(crate) fn at(path: impl Into<PathBuf>, error: impl Into<io::Error>) -> Self {
        Self {
            path: path.into(),
            error: error.into(),
        }
    }

    /// The error with the path in its words, where there is no other place for it.
    pub(crate) fn said(&self) -> io::Error {
        let text = format!("{}: {}", self.path.display(), say::error(&self.error));
        worded(&self.error, text)
    }
}

/// One thing to copy.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub(crate) from: Place,
    /// What it is, when that was looked at a moment ago.
    pub(crate) what: Option<FileType>,
    /// The name it is made under. Nothing may be there, unless `merge` says that a folder is.
    pub(crate) to: Place,
    /// Copy what is in the folder `from` into the folder `to`.
    pub(crate) merge: bool,
}

/// A file or folder that takes the place of another once everything is copied.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) from: PathBuf,
    /// Where it is now.
    pub(crate) now: PathBuf,
    /// Where it goes.
    pub(crate) to: PathBuf,
}

/// A piece copied whole.
#[derive(Debug, Default)]
pub(crate) struct Copied {
    /// What it made and from what: the piece itself, or, merged, each thing new in the folder.
    pub(crate) made: Vec<(PathBuf, PathBuf)>,
    /// What still has to replace something, in a merge.
    pub(crate) parts: Vec<Part>,
    /// Something could not be copied and was left out, and said so. The rest is there.
    pub(crate) partial: bool,
}

/// Copies pieces for one job.
#[derive(Debug)]
pub(crate) struct Copier<'a> {
    state: &'a State,
    purpose: Purpose,
    /// Keys for hashing what is copied, when it is to be read back. They are new for every job,
    /// so no damage can be shaped to go unseen.
    keys: Option<RandomState>,
    threads: usize,
    ways: Ways,
    /// Have the disk take each file before it counts as copied: a network disk says only then
    /// that it is full.
    settle_each: bool,
}

/// How a piece is doing, for the threads that work on it.
#[derive(Debug, Default)]
struct Item {
    stopped: AtomicBool,
    failure: Mutex<Option<Failure>>,
    partial: AtomicBool,
    made: Mutex<Vec<(PathBuf, PathBuf)>>,
    parts: Mutex<Vec<Part>>,
    written: Mutex<Vec<Written>>,
    /// The folder it is copied into, by file system and number.
    top: OnceLock<(u64, u64)>,
    /// The folders a merge made, likewise. Held while one is made, so that another one that the
    /// disk has the same name for is not taken for a folder that was there.
    fresh: Mutex<HashSet<(u64, u64)>>,
}

impl Item {
    fn fail(&self, failure: Failure) {
        self.stopped.store(true, Ordering::Relaxed);
        // The first is the one that matters: others often follow from it.
        lock(&self.failure).get_or_insert(failure);
    }
}

/// A folder being copied: both sides, open.
#[derive(Debug)]
struct Open {
    from: OwnedFd,
    to: OwnedFd,
    from_path: PathBuf,
    to_path: PathBuf,
    about: Stat,
    names: Vec<(CString, FileType)>,
    /// The folder was there before.
    merging: bool,
    /// What still has to be put into it. Its dates and permissions come last, as each new thing
    /// in it changes the one and may be kept out by the other.
    left: AtomicUsize,
}

enum Errand<'a> {
    Pieces(&'a [Piece], &'a [Item]),
    /// The folder at this index of the one it is in.
    Folder(Arc<Open>, usize, &'a Item),
    /// The files from this index to that one.
    Files(Arc<Open>, usize, usize, &'a Item),
}

/// A name on both sides.
#[derive(Clone, Copy)]
struct Side<'a> {
    folder: BorrowedFd<'a>,
    name: &'a CStr,
    path: &'a Path,
}

impl Side<'_> {
    fn full(&self) -> PathBuf {
        self.path.join(OsStr::from_bytes(self.name.to_bytes()))
    }
}

impl<'a> Copier<'a> {
    /// `threads` is how many files the disks in question gain from being given at once.
    pub(crate) fn new(state: &'a State, purpose: Purpose, check: bool, threads: usize) -> Self {
        Self {
            state,
            purpose,
            keys: check.then(RandomState::new),
            threads,
            ways: Ways::default(),
            settle_each: false,
        }
    }

    /// For a destination on a network.
    pub(crate) fn settle_each(mut self, on: bool) -> Self {
        self.settle_each = on;
        self
    }

    /// Copies one piece.
    pub(crate) fn copy(&self, piece: &Piece) -> Result<Copied, Failure> {
        let mut done = self.copy_all(std::slice::from_ref(piece));
        done.pop()
            .unwrap_or_else(|| Err(Failure::at(piece.from.path(), io::ErrorKind::Other)))
    }

    /// Copies several pieces at once. Each comes out whole, and read back when that was asked
    /// for, or not at all.
    pub(crate) fn copy_all(&self, pieces: &[Piece]) -> Vec<Result<Copied, Failure>> {
        let items: Vec<Item> = pieces.iter().map(|_| Item::default()).collect();
        let first = pieces.chunks(BATCH).zip(items.chunks(BATCH)).rev();
        let first = first
            .map(|(pieces, items)| Errand::Pieces(pieces, items))
            .collect();
        share(self.threads, first, |errand, more| self.run(errand, more));
        if self.keys.is_some() {
            self.read_back(pieces, &items);
        }
        let ends = items.into_iter().zip(pieces);
        ends.map(|(item, piece)| end(item, piece)).collect()
    }

    fn run<'i>(&self, errand: Errand<'i>, more: &More<'_, Errand<'i>>) {
        match errand {
            Errand::Pieces(pieces, items) => {
                for (piece, item) in pieces.iter().zip(items) {
                    if let Err(error) = self.piece(piece, item, more) {
                        item.fail(Failure::at(piece.from.path(), error));
                    }
                }
            }
            Errand::Folder(above, index, item) => {
                self.inside(&above, index, item, |from, to| {
                    self.folder(from, to, above.merging, item, more)
                });
                self.put(&above, 1, item);
            }
            Errand::Files(folder, start, end, item) => {
                for index in start..end {
                    self.inside(&folder, index, item, |from, to| {
                        let known = folder.names.get(index).map(|name| name.1);
                        let what = match known {
                            Some(FileType::Unknown) | None => what(from)?,
                            Some(known) => known,
                        };
                        self.file_in(&folder, from, to, what, item)
                    });
                }
                self.put(&folder, end - start, item);
            }
        }
    }

    fn piece<'i>(
        &self,
        piece: &'i Piece,
        item: &'i Item,
        more: &More<'_, Errand<'i>>,
    ) -> io::Result<()> {
        let (from_name, to_name) = (c_name(piece.from.name())?, c_name(piece.to.name())?);
        let from = Side {
            folder: piece.from.folder().as_fd(),
            name: &from_name,
            path: piece.from.folder_path(),
        };
        let to = Side {
            folder: piece.to.folder().as_fd(),
            name: &to_name,
            path: piece.to.folder_path(),
        };
        self.state.check()?;
        let what = piece.what.map_or_else(|| what(from), Ok)?;
        if what == FileType::Directory {
            return self.folder(from, to, piece.merge, item, more);
        }
        if self.other(from, to, what, item)? {
            lock(&item.made).push((from.full(), to.full()));
        }
        Ok(())
    }

    /// Does something with one name of a folder, unless the piece has failed by now.
    fn inside(
        &self,
        folder: &Open,
        index: usize,
        item: &Item,
        work: impl FnOnce(Side<'_>, Side<'_>) -> io::Result<()>,
    ) {
        let Some((name, _)) = folder.names.get(index) else {
            return;
        };
        if item.stopped.load(Ordering::Relaxed) {
            return;
        }
        let from = Side {
            folder: folder.from.as_fd(),
            name,
            path: &folder.from_path,
        };
        let to = Side {
            folder: folder.to.as_fd(),
            name,
            path: &folder.to_path,
        };
        if let Err(error) = self.state.check().and_then(|()| work(from, to)) {
            item.fail(Failure::at(from.full(), error));
        }
    }

    /// Makes the folder `to` and hands on what is in `from`.
    fn folder<'i>(
        &self,
        from: Side<'_>,
        to: Side<'_>,
        merge: bool,
        item: &'i Item,
        more: &More<'_, Errand<'i>>,
    ) -> io::Result<()> {
        let source = open_folder(from.folder, name_path(from.name), false)?;
        let about = fstat(&source)?;
        if item.top.get() == Some(&(about.st_dev, about.st_ino)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a folder can't be copied into itself",
            ));
        }
        // Open to us alone until it is whole.
        let private = Mode::from_raw_mode(0o700);
        let mut merging = false;
        let mut replaces = false;
        let mut to_path = to.full();
        let part;
        let mut name = to.name;
        let mut fresh = merge.then(|| lock(&item.fresh));
        let id = |name| {
            let flags = AtFlags::SYMLINK_NOFOLLOW;
            statat(to.folder, name, flags).map(|about| (about.st_dev, about.st_ino))
        };
        match mkdirat(to.folder, name, private) {
            Ok(()) => {}
            Err(Errno::EXIST)
                if fresh.as_ref().map_or(item.top.get().is_some(), |fresh| {
                    id(name).is_ok_and(|id| fresh.contains(&id))
                }) =>
            {
                part =
                    self.another_name(from, to, |to| Ok(mkdirat(to.folder, to.name, private)?))?;
                name = &part;
                to_path = to.path.join(OsStr::from_bytes(part.to_bytes()));
            }
            Err(Errno::EXIST) if merge => {
                if what(to)? == FileType::Directory {
                    merging = true;
                } else {
                    // A folder where something else was: made beside it, and put in its place
                    // once whole.
                    part = part_name(name)?;
                    name = &part;
                    replaces = true;
                    mkdirat(to.folder, name, private)?;
                    let target = std::mem::replace(
                        &mut to_path,
                        to.path.join(OsStr::from_bytes(part.to_bytes())),
                    );
                    lock(&item.parts).push(Part {
                        from: from.full(),
                        now: to_path.clone(),
                        to: target,
                    });
                }
            }
            Err(error) => return Err(error.into()),
        }
        if let Some(fresh) = fresh.as_mut().filter(|_| !merging) {
            fresh.insert(id(name)?);
        }
        drop(fresh);
        if !merging && !replaces && (merge || item.top.get().is_none()) {
            lock(&item.made).push((from.full(), to_path.clone()));
        }
        let target = open_folder(to.folder, name_path(name), false)?;
        if item.top.get().is_none() {
            let there = fstat(&target)?;
            let _ = item.top.set((there.st_dev, there.st_ino));
        }
        let names = self.names(&source, from, item);
        let folder = Arc::new(Open {
            left: AtomicUsize::new(names.len() + 1),
            from: source,
            to: target,
            from_path: from.full(),
            to_path,
            about,
            names,
            merging,
        });
        hand_on(&folder, item, more);
        self.put(&folder, 1, item);
        Ok(())
    }

    fn names(&self, folder: &OwnedFd, at: Side<'_>, item: &Item) -> Vec<(CString, FileType)> {
        let mut read = Names::default();
        if let Err(error) = read.read(folder) {
            // What came before the error is copied; that the rest is missing is said, and a
            // move then keeps its original.
            self.leave_out(&at.full(), &error, item);
        }
        let mut names: Vec<_> = (0..read.len())
            .map(|index| (read.name_c(index).to_owned(), read.what(index)))
            .collect();
        // Files first, so that they can be handed on in runs.
        names.sort_by_key(|(_, what)| *what == FileType::Directory);
        names
    }

    /// Notes that `count` things were put into `folder`, and finishes it after the last.
    fn put(&self, folder: &Open, count: usize, item: &Item) {
        if folder.left.fetch_sub(count, Ordering::AcqRel) != count
            || folder.merging
            || item.stopped.load(Ordering::Relaxed)
        {
            // A folder that was there keeps its own dates and permissions.
            return;
        }
        let done = attributes::copy(
            folder.from.as_fd(),
            folder.to.as_fd(),
            &folder.about,
            self.purpose,
        );
        if let Err(error) = done {
            item.fail(Failure::at(&folder.from_path, error));
        }
    }

    /// A file inside a folder. When merging, one whose name is taken is made beside the one
    /// there, which goes only after everything is copied, and checked if that was asked for.
    fn file_in(
        &self,
        folder: &Open,
        from: Side<'_>,
        to: Side<'_>,
        what: FileType,
        item: &Item,
    ) -> io::Result<()> {
        match self.other(from, to, what, item) {
            Err(error) if folder.merging && error.kind() == io::ErrorKind::AlreadyExists => {
                let part = part_name(to.name)?;
                let beside = Side { name: &part, ..to };
                if self.other(from, beside, what, item)? {
                    lock(&item.parts).push(Part {
                        from: from.full(),
                        now: beside.full(),
                        to: to.full(),
                    });
                }
                Ok(())
            }
            // Nobody else puts anything here: it is one of ours that the disk has the same name
            // for.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => self
                .another_name(from, to, |to| self.other(from, to, what, item).map(drop))
                .map(drop),
            Ok(true) if folder.merging => {
                lock(&item.made).push((from.full(), to.full()));
                Ok(())
            }
            other => other.map(drop),
        }
    }

    /// Makes `from` with a number, as its name was just taken by something that came with it, and
    /// says so. The name it got.
    fn another_name(
        &self,
        from: Side<'_>,
        to: Side<'_>,
        make: impl Fn(Side<'_>) -> io::Result<()>,
    ) -> io::Result<CString> {
        /// Names tried, should somebody be quicker each time.
        const TRIES: usize = 100;
        let taken = |name: &OsStr| {
            let flags = AtFlags::SYMLINK_NOFOLLOW;
            statat(to.folder, name, flags).is_ok()
        };
        for _ in 0..TRIES {
            let name = c_name(&free(OsStr::from_bytes(to.name.to_bytes()), taken))?;
            match make(Side { name: &name, ..to }) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                made => {
                    made?;
                    self.state.remark(&from.full(), Note::Renamed);
                    return Ok(name);
                }
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// Copies anything but a folder. False when it was left out.
    fn other(&self, from: Side<'_>, to: Side<'_>, what: FileType, item: &Item) -> io::Result<bool> {
        match what {
            FileType::RegularFile => self.file(from, to, item)?,
            FileType::Symlink => link(from, to)?,
            // Devices, pipes and sockets: reading one can wait for ever, or never end.
            _ => {
                let special = io::Error::other("skipped, as it is not a file but a device or pipe");
                self.leave_out(&from.full(), &special, item);
                return Ok(false);
            }
        }
        self.state.file_done();
        Ok(true)
    }

    fn leave_out(&self, path: &Path, error: &io::Error, item: &Item) {
        item.partial.store(true, Ordering::Relaxed);
        self.state.problem(path, error);
    }

    fn file(&self, from: Side<'_>, to: Side<'_>, item: &Item) -> io::Result<()> {
        self.state.passing(OsStr::from_bytes(from.name.to_bytes()));
        let flags = OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NOCTTY;
        // Not waiting: should a pipe have taken its place, opening it would never end.
        let source = openat(
            from.folder,
            from.name,
            flags | OFlags::RDONLY | OFlags::NONBLOCK,
            Mode::empty(),
        )?;
        let about = fstat(&source)?;
        if FileType::from_raw_mode(about.st_mode) != FileType::RegularFile {
            return Err(io::Error::other("it changed into something else"));
        }
        // Never one that is there, nor through a link. Open to us alone until it is whole.
        let target = openat(
            to.folder,
            to.name,
            flags | OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
            Mode::from_raw_mode(0o600),
        )?;
        let (source, target) = (File::from(source), File::from(target));
        let written = self.fill(&source, &target, &about, from, to, item);
        if written.is_err() {
            // The start of a file that looks like all of it is worse than none.
            let _ = rustix::fs::unlinkat(to.folder, to.name, AtFlags::empty());
        }
        written
    }

    fn fill(
        &self,
        source: &File,
        target: &File,
        about: &Stat,
        from: Side<'_>,
        to: Side<'_>,
        item: &Item,
    ) -> io::Result<()> {
        let mut hash = self.keys.as_ref().map(BuildHasher::build_hasher);
        let came = content::copy(source, target, about, &self.ways, self.state, hash.as_mut())?;
        #[cfg(test)]
        tests::meddle(self.state, target, from)?;
        #[cfg(not(test))]
        let _ = from;
        if came == Came::Written
            && let Some(hash) = hash
        {
            lock(&item.written).push(Written::new(to.full(), hash.finish()));
        }
        attributes::copy(source.as_fd(), target.as_fd(), about, self.purpose)?;
        if self.settle_each {
            target.sync_data()?;
        }
        Ok(())
    }
}

/// What became of a piece. One that failed leaves nothing behind.
fn end(item: Item, piece: &Piece) -> Result<Copied, Failure> {
    let made = item.made.into_inner().unwrap_or_default();
    let parts = item.parts.into_inner().unwrap_or_default();
    let failure = item.failure.into_inner().unwrap_or_default();
    let Some(failure) = failure else {
        return Ok(Copied {
            made,
            parts,
            partial: item.partial.into_inner(),
        });
    };
    let ours = made.iter().map(|(_, to)| to);
    for path in ours.chain(parts.iter().map(|part| &part.now)) {
        if let Ok(place) = piece.to.near(path) {
            // It is ours, so it goes even when it was made to be read only.
            let _ = remove::ours(&place);
        }
    }
    Err(failure)
}

/// Hands on what is in `folder`.
fn hand_on<'i>(folder: &Arc<Open>, item: &'i Item, more: &More<'_, Errand<'i>>) {
    let files = folder
        .names
        .partition_point(|(_, what)| *what != FileType::Directory);
    // The last is taken first: the files, while the folder is at hand, then what is below.
    let mut errands: Vec<_> = (files..folder.names.len())
        .rev()
        .map(|index| Errand::Folder(Arc::clone(folder), index, item))
        .collect();
    errands.extend((0..files).step_by(BATCH).rev().map(|start| {
        let end = (start + BATCH).min(files);
        Errand::Files(Arc::clone(folder), start, end, item)
    }));
    if !errands.is_empty() {
        more.add(errands);
    }
}

/// A link is copied as the link it is, with its date.
fn link(from: Side<'_>, to: Side<'_>) -> io::Result<()> {
    let target = readlinkat(from.folder, from.name, Vec::new())?;
    symlinkat(&*target, to.folder, to.name)?;
    if let Ok(about) = statat(from.folder, from.name, AtFlags::SYMLINK_NOFOLLOW) {
        let times = attributes::times(&about);
        let _ = utimensat(to.folder, to.name, &times, AtFlags::SYMLINK_NOFOLLOW);
    }
    Ok(())
}

fn what(at: Side<'_>) -> io::Result<FileType> {
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    let about = statat(at.folder, at.name, flags)?;
    Ok(FileType::from_raw_mode(about.st_mode))
}

fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidFilename.into())
}

fn name_path(name: &CStr) -> &Path {
    Path::new(OsStr::from_bytes(name.to_bytes()))
}

fn part_name(name: &CStr) -> io::Result<CString> {
    let name = OsStr::from_bytes(name.to_bytes());
    let part: OsString = crate::place::part_name(name);
    c_name(&part)
}
