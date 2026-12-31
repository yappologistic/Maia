//! Copies files and whole folders, several small files at once, all of it relative to open
//! folders: a link put in the way while it runs leads nowhere.
//!
//! A copy is made under the name it is given here, which its caller chose to be a hidden one, and
//! gets its real name only once it is whole (see [`landing`](crate::landing)). Should it fail or
//! be cancelled, everything it made is taken away again and nothing else.

pub(crate) mod check;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::hash::RandomState;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use maia_base::files::Attributes;
use maia_base::folder::{About, Folder, Id, Kind, Medium, Names, answers_by_file};
use maia_base::names;
use maia_base::work::lock;
use maia_base::{can, say};

use check::{Answers, Reached, Written};

use crate::archive::free;
use crate::crew::{More, share};
use crate::job::outcome::{Note, worded};
use crate::job::state::State;
use crate::permissions::numbers;
use crate::place::{Place, part_name};
use crate::remove;
use crate::sys::copying::{self, Ways};
use crate::undo::Emptied;

/// Files handed to a thread at a time: enough that taking them costs nothing beside copying.
const BATCH: usize = 16;

/// Whether the result is a new file or the same one in another place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// A copy: a new file.
    Copy,
    /// A move: it keeps everything the other disk can hold, as with `mv`.
    Move,
}

impl Purpose {
    /// What goes along with a file besides its bytes, dates and rights.
    pub(crate) fn attributes(self) -> Attributes {
        match self {
            Self::Copy => Attributes::OfACopy,
            Self::Move => Attributes::All,
        }
    }
}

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
        let text = format!("{}: {}", names::shown(&self.path), say::error(&self.error));
        worded(&self.error, text)
    }
}

/// One thing to copy.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub(crate) from: Place,
    /// What it is, when that was looked at a moment ago.
    pub(crate) what: Option<Kind>,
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
    /// The folders of a move that became one with a folder that was there.
    pub(crate) merged: Vec<Emptied>,
    /// Something could not be copied and was left out, and said so. The rest is there.
    pub(crate) partial: bool,
    /// The disks it was written to. A folder that is merged into can have others mounted in it.
    pub(crate) reached: Vec<Reached>,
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
    /// The disks written to so far, each with the folder that was the first there: where whole disks
    /// are waited for it is held open, one for each however many are copied into.
    disks: Mutex<Vec<Reached>>,
    /// See [`unflushed`](Self::unflushed).
    unflushed: Mutex<Answers>,
}

/// Where the copy of a folder is made.
struct Placed {
    name: OsString,
    path: PathBuf,
    /// The folder was there, and stays as it is.
    merging: bool,
}

/// How a piece is doing, for the threads that work on it.
#[derive(Debug, Default)]
struct Item {
    stopped: AtomicBool,
    failure: Mutex<Option<Failure>>,
    partial: AtomicBool,
    made: Mutex<Vec<(PathBuf, PathBuf)>>,
    parts: Mutex<Vec<Part>>,
    merged: Mutex<Vec<Emptied>>,
    written: Mutex<Vec<Written>>,
    reached: Mutex<Vec<Reached>>,
    /// The folder it is copied into, so that it is known again.
    top: OnceLock<Id>,
    /// The folders a merge made, likewise. Held while one is made, so that another one that the
    /// disk has the same name for is not taken for a folder that was there.
    fresh: Mutex<HashSet<Id>>,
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
    from: Folder,
    from_path: PathBuf,
    /// The places in the copy.
    to: Place,
    /// See [`Side::settles`].
    settles: bool,
    about: About,
    names: Vec<(OsString, Kind)>,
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

/// A name on one of the two sides.
#[derive(Clone, Copy)]
pub(crate) struct Side<'a> {
    pub(crate) folder: &'a Folder,
    pub(crate) name: &'a OsStr,
    pub(crate) path: &'a Path,
    /// Its disk is to take each file that is put here before that counts as copied.
    settles: bool,
}

/// One file to copy, for the system.
pub(crate) struct Order<'a> {
    /// The folder of the original.
    pub(crate) from: &'a Folder,
    /// Nothing may be there.
    pub(crate) to: Side<'a>,
    /// The original, open.
    pub(crate) source: &'a File,
    pub(crate) about: &'a About,
    pub(crate) purpose: Purpose,
    pub(crate) ways: &'a Ways,
    pub(crate) state: &'a State,
    /// What its bytes are hashed with, if the copy is to be read back.
    pub(crate) keys: Option<&'a RandomState>,
    /// Have the disk take it before it counts as copied.
    pub(crate) settle: bool,
}

impl Order<'_> {
    /// An error when the original ended at `reached` and says that it is longer: a disk that fails,
    /// or a server that is gone, can say so by an end that comes too early. Neither the original
    /// may go for such a copy, nor may anybody take that for whole.
    pub(crate) fn is_all(&self, reached: u64) -> io::Result<()> {
        let length = self.about.size;
        // The length of a file of the system itself means nothing.
        if reached >= length || self.from.medium().is_ok_and(|it| it == Medium::System) {
            return Ok(());
        }
        let text = format!("only {reached} of its {length} bytes could be read");
        Err(io::Error::new(io::ErrorKind::UnexpectedEof, text))
    }
}

impl Side<'_> {
    fn full(&self) -> PathBuf {
        self.path.join(self.name)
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
            // Where that cannot be had for a whole disk at once, once all is copied.
            settle_each: !can::FLUSH && (check || purpose == Purpose::Move),
            disks: Mutex::default(),
            unflushed: Mutex::default(),
        }
    }

    /// What it copies takes its own room on the disk.
    pub(crate) fn never_share(&self) {
        self.ways.never_share();
    }

    /// For a destination that says of each file by itself whether it took it.
    pub(crate) fn settle_each(mut self, on: bool) -> Self {
        // One of this computer that is waited for after each file takes them one after the other.
        // Several at once only have each other wait, and all of it takes longer. One on a network
        // can be waited for several times at once.
        if self.settle_each && !on {
            self.threads = 1;
        }
        self.settle_each |= on;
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
                            Some(Kind::Unknown) | None => what(from)?,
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
        let side = |place: &'i Place| Side {
            folder: place.folder(),
            name: place.name(),
            path: place.folder_path(),
            settles: false,
        };
        let (from, mut to) = (side(&piece.from), side(&piece.to));
        self.state.check()?;
        let what = piece.what.map_or_else(|| what(from), Ok)?;
        // What goes into a folder that is there may be on another disk than the folder itself.
        if !(piece.merge && is_folder(to)) {
            to.settles = self.reach(&piece.to, true, item);
        }
        if what == Kind::Folder {
            return self.folder(from, to, piece.merge, item, more);
        }
        if self.other(from, to, what, item)? {
            lock(&item.made).push((from.full(), to.full()));
        }
        Ok(())
    }

    /// Notes that `item` will write to the disk that the folder of `at` is on, and says whether
    /// that is to take each file by itself. The folder can be `held` open until the original goes.
    fn reach(&self, at: &Place, held: bool, item: &Item) -> bool {
        let disk = at.folder().id().ok().map(|id| id.disk);
        let mut disks = lock(&self.disks);
        let known = disks.iter().find(|it| disk.is_some() && it.disk == disk);
        let mut one = known.cloned().unwrap_or_else(|| {
            let one = Reached {
                disk,
                // Elsewhere one that is open would only be in the way: it could not be replaced.
                at: can::FLUSH.then(|| at.clone()),
                by_file: answers_by_file(at.folder_path()),
            };
            if disk.is_some() {
                disks.push(one.clone());
            }
            one
        });
        drop(disks);
        one.at = one.at.or_else(|| held.then(|| at.clone()));
        let by_file = one.by_file;
        let mut reached = lock(&item.reached);
        if disk.is_none() || reached.iter().all(|it| it.disk != disk) {
            reached.push(one);
        }
        by_file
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
            folder: &folder.from,
            name,
            path: &folder.from_path,
            settles: false,
        };
        let to = Side {
            folder: folder.to.folder(),
            name,
            path: folder.to.folder_path(),
            settles: folder.settles,
        };
        if let Err(error) = self.state.check().and_then(|()| work(from, to)) {
            item.fail(Failure::at(from.full(), error));
        }
    }

    /// Makes a folder for the copy of the one at `from`, or takes the one that is there.
    fn new_folder(
        &self,
        from: Side<'_>,
        to: Side<'_>,
        merge: bool,
        item: &Item,
    ) -> io::Result<Placed> {
        let mut merging = false;
        let mut replaces = false;
        let mut path = to.full();
        let mut name = to.name.to_owned();
        let mut fresh = merge.then(|| lock(&item.fresh));
        let id = |name: &OsStr| to.folder.look(name).map(|about| about.id);
        let is_taken = |error: &io::Error| error.kind() == io::ErrorKind::AlreadyExists;
        // Open to us alone until it is whole.
        match to.folder.new_folder(&name) {
            Ok(()) => {}
            Err(error)
                if is_taken(&error)
                    && fresh.as_ref().map_or(item.top.get().is_some(), |fresh| {
                        id(&name).is_ok_and(|id| fresh.contains(&id))
                    }) =>
            {
                name = self.another_name(from, to, |to| to.folder.new_folder(to.name))?;
                path = to.path.join(&name);
            }
            Err(error) if merge && is_taken(&error) => {
                if what(to)? == Kind::Folder {
                    merging = true;
                } else {
                    // A folder where something else was: made beside it, and put in its place
                    // once whole.
                    name = part_name(&name);
                    replaces = true;
                    to.folder.new_folder(&name)?;
                    let target = std::mem::replace(&mut path, to.path.join(&name));
                    lock(&item.parts).push(Part {
                        from: from.full(),
                        now: path.clone(),
                        to: target,
                    });
                }
            }
            Err(error) => return Err(error),
        }
        if let Some(fresh) = fresh.as_mut().filter(|_| !merging) {
            fresh.insert(id(&name)?);
        }
        drop(fresh);
        if !merging && !replaces && (merge || item.top.get().is_none()) {
            lock(&item.made).push((from.full(), path.clone()));
        }
        Ok(Placed {
            name,
            path,
            merging,
        })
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
        let source = from.folder.enter(from.name)?;
        let about = source.about()?;
        if item.top.get() == Some(&about.id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a folder can't be copied into itself",
            ));
        }
        let Placed {
            name,
            path: to_path,
            merging,
        } = self.new_folder(from, to, merge, item)?;
        let target = Place::within(to.folder.enter(&name)?, &to_path);
        if item.top.get().is_none() {
            let _ = item.top.set(target.folder().id()?);
        }
        if merging && self.purpose == Purpose::Move {
            lock(&item.merged).push((from.full(), about.rights.map(numbers)));
        }
        let settles = if merging {
            self.reach(&target, false, item)
        } else if lock(&item.reached).is_empty() {
            // It was there a moment ago.
            return Err(io::ErrorKind::NotFound.into());
        } else {
            to.settles
        };
        let names = self.names(&source, from, item);
        let folder = Arc::new(Open {
            left: AtomicUsize::new(names.len() + 1),
            from: source,
            from_path: from.full(),
            to: target,
            settles,
            about,
            names,
            merging,
        });
        hand_on(&folder, item, more);
        self.put(&folder, 1, item);
        Ok(())
    }

    fn names(&self, folder: &Folder, at: Side<'_>, item: &Item) -> Vec<(OsString, Kind)> {
        let mut read = Names::default();
        if let Err(error) = read.read(folder) {
            // What came before the error is copied; that the rest is missing is said, and a
            // move then keeps its original.
            self.leave_out(&at.full(), &error, item);
        }
        let mut names: Vec<_> = (0..read.len())
            .map(|index| (read.os(index).to_owned(), read.what(index)))
            .collect();
        // Files first, so that they can be handed on in runs.
        names.sort_by_key(|(_, what)| *what == Kind::Folder);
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
        let done = copying::finish_folder(
            &folder.from,
            folder.to.folder(),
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
        what: Kind,
        item: &Item,
    ) -> io::Result<()> {
        match self.other(from, to, what, item) {
            Err(error) if folder.merging && error.kind() == io::ErrorKind::AlreadyExists => {
                let part = part_name(to.name);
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
    ) -> io::Result<OsString> {
        /// Names tried, should somebody be quicker each time.
        const TRIES: usize = 100;
        let taken = |name: &OsStr| to.folder.look(name).is_ok();
        for _ in 0..TRIES {
            let name = free(to.name, taken);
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
    fn other(&self, from: Side<'_>, to: Side<'_>, what: Kind, item: &Item) -> io::Result<bool> {
        match what {
            Kind::File => self.file(from, to, item)?,
            Kind::Link => link(from, to)?,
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
        self.state.passing(from.name);
        let source = from.folder.file(from.name)?;
        let about = About::of(&source)?;
        if about.kind != Kind::File {
            return Err(io::Error::other("it changed into something else"));
        }
        // What is replaced where there is no trash is deleted, and this is all there is then.
        let settle = self.settle_each || to.settles || !self.state.told().is_empty();
        #[cfg(test)]
        lock(&tests::COPIED).push((from.full(), settle));
        let written = copying::file(&Order {
            from: from.folder,
            to,
            source: &source,
            about: &about,
            purpose: self.purpose,
            ways: &self.ways,
            state: self.state,
            keys: self.keys.as_ref(),
            settle,
        })?;
        #[cfg(test)]
        tests::meddle(self.state, to, from).inspect_err(|_| {
            to.folder.remove_file(to.name).unwrap();
        })?;
        if let Some(hash) = written {
            lock(&item.written).push(Written::new(to.full(), hash));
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
            merged: item.merged.into_inner().unwrap_or_default(),
            partial: item.partial.into_inner(),
            reached: item.reached.into_inner().unwrap_or_default(),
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
        .partition_point(|(_, what)| *what != Kind::Folder);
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
    from.folder.copy_link(from.name, to.folder, to.name)
}

fn is_folder(at: Side<'_>) -> bool {
    what(at).is_ok_and(|what| what == Kind::Folder)
}

fn what(at: Side<'_>) -> io::Result<Kind> {
    Ok(at.folder.look(at.name)?.kind)
}
