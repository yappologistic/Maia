//! Moves one thing after the other to where it goes: a rename where the disk is the same, else a
//! copy whose original goes only once the copy is on the other disk.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::is_in_use;
use maia_base::folder::Names;

use super::copying::{Landed, piece_for, settle};
use super::{Target, remove_empty};
use crate::copy::check::{Answers, Reached};
use crate::copy::{Copier, Purpose};
use crate::job::Work;
use crate::job::outcome::worded;
use crate::landing::{self, Old};
use crate::permissions::numbers;
use crate::place::{Place, folded_path};
use crate::remove::{self, Seen};

/// A move to another disk whose copy is whole and in place, and whose original has still to go.
struct Later {
    /// Its number among all moves.
    turn: usize,
    source: Place,
    /// The disks its copy is on.
    reached: Vec<Reached>,
    landed: Landed,
    /// How it looked before copying it began.
    seen: Seen,
}

pub(crate) struct Mover<'a> {
    work: &'a Work<'a>,
    /// How many moves there were.
    turn: usize,
    /// What came of them, by their numbers. Undo goes back in the order they were done, and not in
    /// that in which their originals went.
    done: Vec<(usize, Landed)>,
    later: Vec<Later>,
    /// The folders that the originals of those are in, at any depth, [`folded_path`] as the next: a
    /// disk may take two spellings for one, and to finish one too early costs only a wait.
    above: HashSet<PathBuf>,
    /// Where those originals are.
    waiting: HashSet<PathBuf>,
    last: Option<Place>,
    /// For what goes to another disk, made when the first thing does.
    copier: Option<Copier<'a>>,
    /// What the other disks said. From a failure on no original goes for a copy there.
    answers: Answers,
}

impl<'a> Mover<'a> {
    pub(crate) fn new(work: &'a Work<'a>) -> Self {
        Self {
            work,
            turn: 0,
            done: Vec::new(),
            later: Vec::new(),
            above: HashSet::new(),
            waiting: HashSet::new(),
            last: None,
            copier: None,
            answers: Answers::default(),
        }
    }

    /// Moves `source` to `target`, and notes what came of it. Nothing is final before
    /// [`finish`](Self::finish). Says whether all of it is where it goes.
    pub(crate) fn go(&mut self, source: &Path, target: &Target) -> bool {
        self.work.state.current_path(source);
        self.turn += 1;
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
                    self.done.push((self.turn, landed));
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
                let gone = landing::over_older(from, place, &from.path(), self.work);
                let (to, old) = gone.map_err(|error| {
                    // Where a folder that is worked in is held, that is by us and no other program.
                    let is_inside = is_in_use(&error)
                        && folded_path(&from.path()).starts_with(folded_path(&place.path()));
                    let text = "it can't take the place of the folder it is in";
                    if is_inside {
                        worded(&error, text.to_owned())
                    } else {
                        error
                    }
                })?;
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
                let rights = inside.folder().about()?.rights;
                Ok((inside, to.enter()?, rights))
            });
            let (inside_from, inside_to, rights) = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    self.work.state.problem(&from.path(), &error);
                    landed.whole = false;
                    continue;
                }
            };
            empty.push((from, rights.map(numbers)));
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
        while let Some((folder, rights)) = empty.pop() {
            // One that something was left in stays, with it.
            if remove_empty(&folder).is_ok() {
                landed.emptied.push((folder.path(), rights));
            }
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
        let copier = self.copier.get_or_insert_with(|| {
            let paths = [source.as_path(), target.place().folder_path()];
            self.work.copier(Purpose::Move, paths.into_iter())
        });
        let seen = Seen::of(from, self.work.state);
        let (mut piece, target) = piece_for(from.clone(), target.clone());
        // The copy has to be found under its name when the original is gone, whatever happens.
        piece.to = piece.to.settled();
        let (landed, reached) = match copier.copy(&piece) {
            Ok(mut copied) => {
                let reached = std::mem::take(&mut copied.reached);
                (settle(self.work, &piece, &target, copied), reached)
            }
            Err(failure) => {
                self.answers.heed(copier.unflushed());
                self.work.fail(&source, &failure);
                return false;
            }
        };
        let whole = landed.whole;
        if whole {
            let source = folded_path(&source);
            for folder in source.ancestors().skip(1) {
                if !self.above.insert(folder.to_path_buf()) {
                    break;
                }
            }
            self.waiting.insert(source);
            self.later.push(Later {
                turn: self.turn,
                source: from.clone(),
                reached,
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
    pub(crate) fn finish_below(&mut self, path: &Path) {
        if !self.later.is_empty() {
            let path = folded_path(path);
            if self.above.contains(&path) {
                self.finish_those(|source| source.starts_with(&path));
            }
        }
        // Windows keeps a folder that is held.
        let is_below = |last: &Place| {
            let held = last.folder_path();
            // Nearly always it is not as deep, and nothing has to be folded.
            held.components().count() >= path.components().count()
                && folded_path(held).starts_with(folded_path(path))
        };
        if self.last.as_ref().is_some_and(is_below) {
            self.last = None;
        }
    }

    /// Finishes what went from `path`, or from a folder above it that went whole: something else is
    /// about to go there.
    pub(crate) fn make_way(&mut self, path: &Path) {
        if self.later.is_empty() {
            return;
        }
        let path = folded_path(path);
        if path.ancestors().any(|at| self.waiting.contains(at)) {
            self.finish_those(|source| path.starts_with(source));
        }
    }

    fn finish_those(&mut self, which: impl Fn(&Path) -> bool) {
        let all = std::mem::take(&mut self.later);
        let (now, others) = all
            .into_iter()
            .partition(|later| which(&folded_path(&later.source.path())));
        self.later = others;
        self.let_go(now);
    }

    /// Finishes all, and writes down what was moved.
    pub(crate) fn finish(mut self) {
        let all = std::mem::take(&mut self.later);
        self.let_go(all);
        self.done.sort_by_key(|(turn, _)| *turn);
        for (_, landed) in self.done {
            landed.write_down(self.work);
        }
    }

    /// Deletes the originals of what went to other disks, once the copies are on them and not only
    /// in memory: a write that fails late (a stick pulled out) must not find the original gone.
    ///
    /// Each disk is waited for once and not each item: a thousand photos on a stick are a
    /// thousand items.
    fn let_go(&mut self, all: Vec<Later>) {
        // What was copied since has to be waited for again.
        self.answers.ask_again();
        for later in all {
            let source = later.source.path();
            if let Some(error) = self.answers.wait(&later.reached, self.work.state) {
                let error = maia_base::say::error(error);
                let text = format!(
                    "the copy may not be on the disk yet, so the original was kept: {error}"
                );
                self.work.state.problem(&source, &io::Error::other(text));
                later.landed.leave_both(self.work);
                continue;
            }
            match remove::original(&later.source, &later.seen) {
                Ok(()) => self.done.push((later.turn, later.landed)),
                Err(failure) => {
                    self.work.fail(&source, &failure);
                    later.landed.leave_both(self.work);
                }
            }
        }
    }
}
