//! Deletes files and whole folders for good, relative to open folders and several at a time.
//!
//! Nothing outside is ever touched: a link is removed, not followed, and a disk mounted inside
//! stays as it is, with the folders above it.

mod seen;
#[cfg(test)]
mod tests;

use std::ffi::{CStr, CString, OsStr};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use maia_base::work::{lock, threads};
use maia_fs::walk::{Names, open_folder};
use rustix::fs::{AtFlags, FileType, Mode, StatxAttributes, StatxFlags, fchmod, statx, unlinkat};
use rustix::io::Errno;

pub(crate) use seen::Seen;

use crate::copy::Failure;
use crate::crew::{More, share};
use crate::job::state::State;
use crate::place::Place;

/// Names removed by one thread at a time.
const BATCH: usize = 64;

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

/// A folder whose contents are going.
struct Folder {
    open: OwnedFd,
    path: PathBuf,
    names: Vec<(CString, FileType)>,
    /// The folder it is in, and its index there; none for the first.
    up: Option<(Arc<Folder>, usize)>,
    /// What is in it and not yet dealt with.
    left: AtomicUsize,
    /// Something in it stays, so it does as well.
    stays: AtomicBool,
}

enum Errand {
    Folder(Arc<Folder>, usize),
    Files(Arc<Folder>, usize, usize),
}

struct Removal<'a> {
    top: &'a Place,
    state: Option<&'a State>,
    ours: bool,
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
        let about = at.stat().map_err(fail)?;
        if FileType::from_raw_mode(about.st_mode) != FileType::Directory {
            return at.unlink().map_err(fail);
        }
        let removal = Removal {
            top: at,
            state,
            ours,
            seen,
            failure: Mutex::default(),
        };
        let folder = open_folder(at.folder(), Path::new(at.name()), false)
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
        open: OwnedFd,
        path: PathBuf,
        up: Option<(Arc<Folder>, usize)>,
    ) -> io::Result<Arc<Folder>> {
        if is_mounted(&open) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "another disk is mounted here",
            ));
        }
        if self.ours {
            let _ = fchmod(&open, Mode::from_raw_mode(0o700));
        }
        let mut read = Names::default();
        read.read(&open)?;
        let mut names: Vec<_> = (0..read.len())
            .map(|index| (read.name_c(index).to_owned(), read.what(index)))
            .collect();
        names.sort_by_key(|(_, what)| *what == FileType::Directory);
        Ok(Arc::new(Folder {
            open,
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
                let path = above.path.join(os(name));
                let entered = self
                    .checkpoint()
                    .and_then(|()| self.known(&above, name))
                    .and_then(|()| open_folder(&above.open, Path::new(os(name)), false))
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
                    let known = self.checkpoint().and_then(|()| self.known(&folder, name));
                    let gone = known.and_then(|()| {
                        match unlinkat(&folder.open, name, AtFlags::empty()) {
                            // Someone else was quicker, which is just as well.
                            Ok(()) | Err(Errno::NOENT) => Ok(()),
                            Err(error) => Err(error.into()),
                        }
                    });
                    match gone {
                        Ok(()) => {
                            if let Some(state) = self.state {
                                state.passing(os(name));
                                state.file_done();
                            }
                        }
                        Err(error) => self.keep(&folder, folder.path.join(os(name)), error),
                    }
                }
                self.done(&folder, end - start);
            }
        }
    }

    fn checkpoint(&self) -> io::Result<()> {
        self.state.map_or(Ok(()), State::check)
    }

    /// An error when `name` is not what was copied.
    fn known(&self, folder: &Folder, name: &CStr) -> io::Result<()> {
        match self.seen {
            Some(seen) if !seen.is_same(&folder.open, &folder.path, os(name)) => Err(has_changed()),
            _ => Ok(()),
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
            let gone = match above {
                _ if stays => Ok(()),
                Some((above, name)) => unlinkat(&above.open, name, AtFlags::REMOVEDIR),
                None => unlinkat(self.top.folder(), self.top.name(), AtFlags::REMOVEDIR),
            };
            let Some((above, _)) = above else {
                if let Err(error) = gone {
                    self.keep(&folder, folder.path.clone(), error.into());
                }
                return;
            };
            if stays {
                above.stays.store(true, Ordering::Relaxed);
            } else if let Err(error) = gone {
                self.keep(above, folder.path.clone(), error.into());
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
        .partition_point(|(_, what)| *what != FileType::Directory);
    let folders = (files..count).map(|index| Errand::Folder(Arc::clone(folder), index));
    let runs = (0..files).step_by(BATCH);
    let runs = runs.map(|at| Errand::Files(Arc::clone(folder), at, (at + BATCH).min(files)));
    folders.chain(runs).collect()
}

fn os(name: &CStr) -> &OsStr {
    OsStr::from_bytes(name.to_bytes())
}

/// Whether the folder is where another file system begins. Kernels before 5.8 do not say; its
/// removal then fails at the end, as it is in use.
fn is_mounted(folder: &OwnedFd) -> bool {
    statx(folder, c"", AtFlags::EMPTY_PATH, StatxFlags::empty())
        .is_ok_and(|about| about.stx_attributes.contains(StatxAttributes::MOUNT_ROOT))
}
