//! Deletes files and whole folders for good, relative to open folders and several at a time.
//!
//! Nothing outside is ever touched: a link is removed, not followed, and a disk mounted inside
//! stays as it is, with the folders above it.

mod seen;
#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::SystemTime;

use maia_base::folder::{self, About, Id, Kind, Names};
use maia_base::work::{lock, threads};

pub(crate) use seen::Seen;

use crate::copy::Failure;
use crate::crew::{More, share};
use crate::job::state::State;
use crate::place::Place;

/// Names removed by one thread at a time.
const BATCH: usize = 64;

/// Old files of the person's that lie where only ours do, as they could go nowhere else. The one
/// who asked was told where.
static SPARED: Mutex<Vec<Spared>> = Mutex::new(Vec::new());

/// One of them. Whatever gets its number once it is gone has another date.
type Spared = (Id, SystemTime);

fn spared(about: &About) -> Spared {
    (about.id, about.modified)
}

/// Has [`ours`] leave what is at `at` alone from now on.
pub(crate) fn spare(at: &Place) {
    lock(&SPARED).extend(at.look().map(|about| spared(&about)));
}

/// Removes what a job made itself, read only or not. It cannot be stopped: half of it is of no
/// use to anyone.
pub(crate) fn ours(at: &Place) -> io::Result<()> {
    Removal::run(at, None, true, None).map_err(|failure| failure.error)
}

/// Removes what the person asked to delete, and goes on past what cannot be; the first of those
/// is the failure.
pub(crate) fn everything(at: &Place, state: &State) -> Result<(), Failure> {
    Removal::run(at, Some(state), false, None)
}

/// Removes the original of a move once its copy is safe. If anything in it is not as it was
/// `seen` before copying it began, the change is not in the copy, so all of it stays. What
/// changes or comes while the rest is going stays too, with the folders above it.
pub(crate) fn original(at: &Place, seen: &Seen) -> Result<(), Failure> {
    if let Some(changed) = seen.first_changed(at) {
        return Err(Failure::at(changed, has_changed()));
    }
    Removal::run(at, None, false, Some(seen))
}

fn has_changed() -> io::Error {
    io::Error::other("it changed while it was being moved, so the original was kept too")
}

/// What is on a disk that is mounted in a folder is not part of that folder, and stays as it is.
pub(crate) fn mounted_here() -> io::Error {
    io::Error::new(io::ErrorKind::ResourceBusy, "another disk is mounted here")
}

/// A folder whose contents are going.
struct Folder {
    /// Closed before it goes itself: some systems keep a folder that is open.
    open: RwLock<Option<folder::Folder>>,
    path: PathBuf,
    names: Vec<(OsString, Kind)>,
    /// The folder it is in, and its index there; none for the first.
    up: Option<(Arc<Folder>, usize)>,
    /// What is in it and not yet dealt with.
    left: AtomicUsize,
    /// Something in it stays, so it does as well.
    stays: AtomicBool,
}

impl Folder {
    /// Does something in it. Only the last thing done in it closes it.
    fn with<T>(&self, work: impl FnOnce(&folder::Folder) -> io::Result<T>) -> io::Result<T> {
        let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
        open.as_ref()
            .map_or(Err(io::ErrorKind::NotFound.into()), work)
    }

    fn close(&self) {
        let mut open = self.open.write().unwrap_or_else(PoisonError::into_inner);
        *open = None;
    }
}

enum Errand {
    Folder(Arc<Folder>, usize),
    Files(Arc<Folder>, usize, usize),
}

struct Removal<'a> {
    top: &'a Place,
    state: Option<&'a State>,
    ours: bool,
    /// Never goes with what is ours.
    spared: Vec<Spared>,
    /// Only what is as it was then goes.
    seen: Option<&'a Seen>,
    failure: Mutex<Option<Failure>>,
}

impl Removal<'_> {
    fn run(
        at: &Place,
        state: Option<&State>,
        ours: bool,
        seen: Option<&Seen>,
    ) -> Result<(), Failure> {
        let fail = |error: io::Error| Failure::at(at.path(), error);
        let about = at.look().map_err(fail)?;
        if !ours {
            about.may_go().map_err(fail)?;
        }
        let removal = Removal {
            top: at,
            state,
            ours,
            spared: if ours {
                lock(&SPARED).clone()
            } else {
                Vec::new()
            },
            seen,
            failure: Mutex::default(),
        };
        removal.spares(&about).map_err(fail)?;
        if !about.is_folder() {
            let held = removal.known(at.folder(), at.folder_path(), at.name());
            let _held = held.map_err(fail)?;
            return at.unlink().map_err(fail);
        }
        let folder = at
            .folder()
            .enter(at.name())
            .and_then(|open| removal.enter(open, at.path(), None))
            .map_err(fail)?;
        let first = errands(&folder);
        if first.is_empty() {
            removal.done(&folder, 0);
        }
        share(threads(4), first, |errand, more| removal.go(errand, more));
        match removal.failure.into_inner().unwrap_or_default() {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    fn enter(
        &self,
        open: folder::Folder,
        path: PathBuf,
        up: Option<(Arc<Folder>, usize)>,
    ) -> io::Result<Arc<Folder>> {
        if open.is_mounted() {
            return Err(mounted_here());
        }
        if self.ours {
            let _ = open.unlock();
        }
        let mut read = Names::default();
        read.read(&open)?;
        let mut names: Vec<_> = (0..read.len())
            .map(|index| (read.os(index).to_owned(), read.what(index)))
            .collect();
        names.sort_by_key(|(_, what)| *what == Kind::Folder);
        Ok(Arc::new(Folder {
            open: RwLock::new(Some(open)),
            path,
            left: AtomicUsize::new(names.len()),
            names,
            up,
            stays: AtomicBool::new(false),
        }))
    }

    fn go(&self, errand: Errand, more: &More<'_, Errand>) {
        match errand {
            Errand::Folder(above, index) => {
                let Some((name, _)) = above.names.get(index) else {
                    return;
                };
                let path = above.path.join(name);
                let entered = self
                    .checkpoint()
                    .and_then(|()| {
                        above.with(|open| {
                            let _held = self.known(open, &above.path, name)?;
                            open.enter(name)
                        })
                    })
                    .and_then(|open| {
                        self.enter(open, path.clone(), Some((Arc::clone(&above), index)))
                    });
                match entered {
                    Ok(folder) => {
                        let errands = errands(&folder);
                        if errands.is_empty() {
                            self.done(&folder, 0);
                        } else {
                            more.add(errands);
                        }
                    }
                    Err(error) => {
                        self.keep(&above, path, error);
                        self.done(&above, 1);
                    }
                }
            }
            Errand::Files(folder, start, end) => {
                for (name, _) in folder.names.get(start..end).unwrap_or_default() {
                    let gone = self.checkpoint().and_then(|()| {
                        folder.with(|open| {
                            let _held = self.known(open, &folder.path, name)?;
                            match open.remove_file(name) {
                                // Someone else was quicker, which is just as well.
                                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                                other => other,
                            }
                        })
                    });
                    match gone {
                        Ok(()) => {
                            if let Some(state) = self.state {
                                state.passing(name);
                                state.file_done();
                            }
                        }
                        Err(error) => self.keep(&folder, folder.path.join(name), error),
                    }
                }
                self.done(&folder, end - start);
            }
        }
    }

    fn checkpoint(&self) -> io::Result<()> {
        self.state.map_or(Ok(()), State::check)
    }

    fn spares(&self, about: &About) -> io::Result<()> {
        if self.spared.contains(&spared(about)) {
            let text = "it is the only one there is of an old file";
            return Err(io::Error::other(text));
        }
        Ok(())
    }

    /// An error when `name` is to be spared or is not what was copied. It stays that while what
    /// comes back is there.
    fn known(
        &self,
        folder: &folder::Folder,
        path: &Path,
        name: &OsStr,
    ) -> io::Result<Option<File>> {
        if !self.spared.is_empty() {
            self.spares(&folder.look(name)?)?;
        }
        match self.seen {
            Some(seen) => seen.hold(folder, path, name),
            None => Ok(None),
        }
    }

    fn keep(&self, folder: &Folder, path: PathBuf, error: io::Error) {
        folder.stays.store(true, Ordering::Relaxed);
        lock(&self.failure).get_or_insert_with(|| Failure::at(path, error));
    }

    /// Notes that `count` things in `folder` were dealt with. After the last one the folder goes
    /// itself, and is then one thing less in the folder above.
    fn done(&self, folder: &Arc<Folder>, count: usize) {
        let mut folder = Arc::clone(folder);
        let mut count = count;
        while folder.left.fetch_sub(count, Ordering::AcqRel) == count {
            let stays = folder.stays.load(Ordering::Relaxed);
            let above = folder.up.as_ref().and_then(|(above, index)| {
                let (name, _) = above.names.get(*index)?;
                Some((above, name))
            });
            folder.close();
            let gone = match above {
                _ if stays => Ok(()),
                Some((above, name)) => above.with(|open| open.remove_folder(name)),
                None => self.top.folder().remove_folder(self.top.name()),
            };
            let Some((above, _)) = above else {
                if let Err(error) = gone {
                    self.keep(&folder, folder.path.clone(), error);
                }
                return;
            };
            if stays {
                above.stays.store(true, Ordering::Relaxed);
            } else if let Err(error) = gone {
                self.keep(above, folder.path.clone(), error);
            }
            count = 1;
            let above = Arc::clone(above);
            folder = above;
        }
    }
}

fn errands(folder: &Arc<Folder>) -> Vec<Errand> {
    let count = folder.names.len();
    let files = folder
        .names
        .partition_point(|(_, what)| *what != Kind::Folder);
    let folders = (files..count).map(|index| Errand::Folder(Arc::clone(folder), index));
    let runs = (0..files).step_by(BATCH);
    let runs = runs.map(|at| Errand::Files(Arc::clone(folder), at, (at + BATCH).min(files)));
    folders.chain(runs).collect()
}
