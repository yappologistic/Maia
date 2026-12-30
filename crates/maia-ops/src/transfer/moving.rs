//! Moves one thing after the other to where it goes: a rename where the disk is the same, else a
//! copy whose original goes only once the copy is on the other disk.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::folder::Names;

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
    /// The folders that the originals of those are in, at any depth.
    above: HashSet<PathBuf>,
    last: Option<Place>,
    /// For what goes to another disk, made when the first thing does.
    copier: Option<Copier<'a>>,
    /// The disks that did not take all that was written to them, and what to say of it. A disk says
    /// that only once, of whichever file it was: from then on no original goes for a copy there.
    failed: Vec<(Option<u64>, String)>,
}

impl<'a> Mover<'a> {
    pub(crate) fn new(work: &'a Work<'a>) -> Self {
        Self {
            work,
            later: Vec::new(),
            above: HashSet::new(),
            last: None,
            copier: None,
            failed: Vec::new(),
        }
    }

    /// Moves `source` to `target`, and notes what came of it. Nothing is final before
    /// [`finish`](Self::finish). Says whether all of it is where it goes.
    pub(crate) fn go(&mut self, source: &Path, target: &Target) -> bool {
        self.work.state.current_path(source);
        let from = match &self.last {
            Some(last) => last.near(source),
            None => Place::new(source),
        };
        let moved = from.and_then(|from| {
            self.last = Some(from.clone());
            self.finish_below(&from.path());
            match self.rename(&from, target) {
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                    Ok(self.far(&from, target))
                }
                other => other.map(|landed| {
                    let whole = landed.whole;
                    landed.write_down(self.work);
                    whole
                }),
            }
        });
        let whole = moved.unwrap_or_else(|error| {
            self.work.state.problem(source, &error);
            false
        });
        self.work.state.item_done();
        whole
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
        if from.look()?.id.disk != to.look()?.id.disk {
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
                let name = names.os(index);
                let (one, there) = (inside_from.beside(name), inside_to.beside(name));
                let moved = match one.move_to(&there) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        let is_folder = |at: &Place| at.look().is_ok_and(|at| at.is_folder());
                        if is_folder(&one) && is_folder(&there) {
                            folders.push((one, there));
                            continue;
                        }
                        landed.over(self.work, &one, &there, &one.path())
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
        // Each closed when its turn is over, so that the one it is in can go next.
        while let Some(folder) = empty.pop() {
            // One that something was left in stays, with it.
            let _ = remove_empty(&folder);
        }
        Ok(landed)
    }

    /// Copies to another disk, and says whether all of it is there. The original goes at the end.
    fn far(&mut self, from: &Place, target: &Target) -> bool {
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
        let (mut piece, target) = piece_for(from.clone(), target.clone());
        // The copy has to be found under its name when the original is gone, whatever happens.
        piece.to = piece.to.settled();
        let landed = match copier.copy(&piece) {
            Ok(copied) => settle(self.work, &piece, &target, copied),
            Err(failure) => {
                self.work.fail(&source, &failure);
                return false;
            }
        };
        let whole = landed.whole;
        if whole {
            for folder in source.ancestors().skip(1) {
                if !self.above.insert(folder.to_path_buf()) {
                    break;
                }
            }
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
        whole
    }

    /// Finishes what went out of the folder at `path`, which is about to go itself: else it would
    /// go once more with that, and the folder would change while it is on its way.
    fn finish_below(&mut self, path: &Path) {
        if self.above.contains(path) {
            let all = std::mem::take(&mut self.later);
            let is_below = |later: &Later| later.source.path().starts_with(path);
            let (below, others) = all.into_iter().partition(is_below);
            self.later = others;
            self.let_go(below);
        }
    }

    /// Finishes all.
    pub(crate) fn finish(mut self) {
        let all = std::mem::take(&mut self.later);
        self.let_go(all);
    }

    /// What went wrong on `disk` before. One that does not say which it is may be any of them.
    fn failure(&self, disk: Option<u64>) -> Option<&str> {
        let is_it = |known: Option<u64>| known.is_none() || disk.is_none() || known == disk;
        let failed = self.failed.iter().find(|(known, _)| is_it(*known));
        failed.map(|(_, error)| error.as_str())
    }

    /// Deletes the originals of what went to other disks, once the copies are on them and not only
    /// in memory: a write that fails late (a stick pulled out) must not find the original gone.
    ///
    /// Each disk is waited for once and not each item: a thousand photos on a stick are a
    /// thousand items.
    fn let_go(&mut self, all: Vec<Later>) {
        // Only for these: what is copied later has to be waited for again.
        let mut safe: Vec<u64> = Vec::new();
        for later in all {
            // The first of each disk was open before anything was written there, so it is told of
            // every write that failed.
            let disk = later.to.folder().id().ok().map(|id| id.disk);
            if self.failure(disk).is_none() && !disk.is_some_and(|disk| safe.contains(&disk)) {
                self.work.state.settling();
                match flush(&later.to) {
                    // One that does not say which it is may be another one each time.
                    Ok(()) => safe.extend(disk),
                    Err(error) => self.failed.push((disk, maia_base::say::error(&error))),
                }
            }
            let source = later.source.path();
            if let Some(error) = self.failure(disk) {
                let text = format!(
                    "the copy may not be on the disk yet, so the original was kept: {error}"
                );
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
        return Err(io::Error::other("it was pulled out"));
    }
    #[cfg(test)]
    if let Some(folder) = to
        .path()
        .ancestors()
        .find(|folder| folder.ends_with(crate::copy::tests::UNFLUSHED_ONCE))
        && std::fs::create_dir(folder.join("told")).is_ok()
    {
        return Err(io::Error::other("a write failed"));
    }
    to.folder().flush()
}
