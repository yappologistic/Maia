//! Moves one thing after the other to where it goes: a rename where the disk is the same, else a
//! copy whose original goes only once the copy is on the other disk.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use maia_fs::walk::Names;
use rustix::fs::{FileType, fstat, syncfs};

use super::copying::{Landed, piece_for, settle};
use super::{Target, remove_empty};
use crate::copy::{Copier, Purpose};
use crate::job::Work;
use crate::landing::{self, Old};
use crate::place::Place;
use crate::remove::{self, Seen};

/// A move to another disk whose copy is whole and in place, and whose original has still to go.
struct Later {
    source: Place,
    /// A place in the folder it went to.
    to: Place,
    landed: Landed,
    /// How it looked before copying it began.
    seen: Seen,
}

pub(crate) struct Mover<'a> {
    work: &'a Work<'a>,
    later: Vec<Later>,
    last: Option<Place>,
    /// For what goes to another disk, made when the first thing does.
    copier: Option<Copier<'a>>,
}

impl<'a> Mover<'a> {
    pub(crate) fn new(work: &'a Work<'a>) -> Self {
        Self {
            work,
            later: Vec::new(),
            last: None,
            copier: None,
        }
    }

    /// Moves `source` to `target`, and notes what came of it. Nothing is final before
    /// [`finish`](Self::finish).
    pub(crate) fn go(&mut self, source: &Path, target: &Target) {
        self.work.state.current_path(source);
        let from = match &self.last {
            Some(last) => last.near(source),
            None => Place::new(source),
        };
        let moved = from.and_then(|from| {
            self.last = Some(from.clone());
            match self.rename(&from, target) {
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                    self.far(&from, target);
                    Ok(())
                }
                other => other.map(|landed| landed.write_down(self.work)),
            }
        });
        if let Err(error) = moved {
            self.work.state.problem(source, &error);
        }
        self.work.state.item_done();
    }

    fn rename(&self, from: &Place, target: &Target) -> io::Result<Landed> {
        let mut landed = Landed {
            whole: true,
            ..Landed::default()
        };
        let to = match target {
            Target::Beside(place) => landing::beside(from, place, place.name())?,
            Target::Exactly(place) => {
                from.move_to(place)?;
                place.clone()
            }
            Target::Over(place) | Target::Mirror(place) => {
                // The two change places, and what was there goes to the trash from where the
                // new one came from.
                let (to, old) = landing::over_older(from, place, &from.path(), self.work)?;
                if let Old::Trashed(_) = old {
                    landed.replaced.push(to.path());
                }
                to
            }
            Target::Merge(place) => return self.merge(from, place),
        };
        self.work.state.came(&to.path());
        landed.pairs.push((from.path(), to.path()));
        Ok(landed)
    }

    /// Moves what is in the folder `from` into the folder `to`, one level at a time.
    fn merge(&self, from: &Place, to: &Place) -> io::Result<Landed> {
        if from.stat()?.st_dev != to.stat()?.st_dev {
            return Err(io::ErrorKind::CrossesDevices.into());
        }
        let mut landed = Landed {
            whole: true,
            ..Landed::default()
        };
        let mut folders = vec![(from.clone(), to.clone())];
        // Those to take away at the end, each before the one it is in.
        let mut empty = Vec::new();
        while let Some((from, to)) = folders.pop() {
            let mut names = Names::default();
            let opened = from.enter().and_then(|inside| {
                names.read(inside.folder())?;
                Ok((inside, to.enter()?))
            });
            let (inside_from, inside_to) = match opened {
                Ok(both) => both,
                Err(error) => {
                    self.work.state.problem(&from.path(), &error);
                    landed.whole = false;
                    continue;
                }
            };
            empty.push(from);
            for index in 0..names.len() {
                if self.work.state.stop() {
                    return Ok(landed);
                }
                let name = OsStr::from_bytes(names.name(index));
                let (one, there) = (inside_from.beside(name), inside_to.beside(name));
                let is_folder = |at: &Place| {
                    at.stat()
                        .is_ok_and(|at| FileType::from_raw_mode(at.st_mode).is_dir())
                };
                let moved = match one.move_to(&there) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        if is_folder(&one) && is_folder(&there) {
                            folders.push((one, there));
                            continue;
                        }
                        let done = landing::over_older(&one, &there, &one.path(), self.work);
                        done.map(|(there, old)| {
                            if matches!(old, Old::Trashed(_)) {
                                landed.replaced.push(there.path());
                            }
                            there
                        })
                    }
                    other => other.map(|()| there),
                };
                match moved {
                    Ok(there) => {
                        self.work.state.came(&there.path());
                        landed.pairs.push((one.path(), there.path()));
                    }
                    // One disk at two places: between them everything has to be copied.
                    Err(error)
                        if error.kind() == io::ErrorKind::CrossesDevices
                            && landed.pairs.is_empty()
                            && landed.whole =>
                    {
                        return Err(error);
                    }
                    Err(error) => {
                        self.work.state.problem(&one.path(), &error);
                        landed.whole = false;
                    }
                }
            }
        }
        for folder in empty.iter().rev() {
            // One that something was left in stays, with it.
            let _ = remove_empty(folder);
        }
        Ok(landed)
    }

    /// Copies to another disk. The original goes at the end.
    fn far(&mut self, from: &Place, target: &Target) {
        let source = from.path();
        let size = crate::measure::size_of(
            std::slice::from_ref(&source),
            self.work.state.cancel_signal(),
        );
        self.work.expect_more(size);
        let to = target.place().clone();
        let copier = self.copier.get_or_insert_with(|| {
            let paths = [source.as_path(), to.folder_path()];
            self.work.copier(Purpose::Move, paths.into_iter())
        });
        let seen = Seen::of(from, self.work.state);
        let (piece, target) = piece_for(from.clone(), target.clone());
        let landed = match copier.copy(&piece) {
            Ok(copied) => settle(self.work, &piece, &target, copied),
            Err(failure) => return self.work.fail(&source, &failure),
        };
        if landed.whole {
            self.later.push(Later {
                source: from.clone(),
                to,
                landed,
                seen,
            });
        } else {
            let error = io::Error::other("not all of it could be copied, so the original was kept");
            self.work.state.problem(&source, &error);
            landed.leave_both(self.work);
        }
    }

    /// Deletes the originals of what went to other disks, once the copies are on them and not only
    /// in memory: a write that fails late (a stick pulled out) must not find the original gone.
    ///
    /// Each disk is waited for once and not each item: a thousand photos on a stick are a
    /// thousand items.
    pub(crate) fn finish(self) {
        let mut flushed: Vec<(Option<u64>, Result<(), String>)> = Vec::new();
        for later in self.later {
            // The first of each disk was open before anything was written there, so it is told of
            // every write that failed.
            let disk = fstat(later.to.folder()).ok().map(|about| about.st_dev);
            // One that does not say which it is may be another one each time.
            let known = flushed
                .iter()
                .find(|(known, _)| disk.is_some() && *known == disk);
            let safe = if let Some((_, safe)) = known {
                safe.clone()
            } else {
                self.work.state.settling();
                let safe = flush(&later.to).map_err(|error| {
                    let error = maia_base::say::error(&error);
                    format!(
                        "the copy may not be on the disk yet, so the original was kept: {error}"
                    )
                });
                flushed.push((disk, safe.clone()));
                safe
            };
            let source = later.source.path();
            if let Err(text) = safe {
                self.work.state.problem(&source, &io::Error::other(text));
                later.landed.leave_both(self.work);
                continue;
            }
            match remove::original(&later.source, &later.seen) {
                Ok(()) => later.landed.write_down(self.work),
                Err(failure) => {
                    self.work.fail(&source, &failure);
                    later.landed.leave_both(self.work);
                }
            }
        }
    }
}

/// Has all that was written to the disk of `to` reach it.
fn flush(to: &Place) -> io::Result<()> {
    #[cfg(test)]
    if to
        .path()
        .ancestors()
        .any(|folder| folder.ends_with(crate::copy::tests::UNFLUSHED))
    {
        return Err(rustix::io::Errno::IO.into());
    }
    Ok(syncfs(to.folder())?)
}
