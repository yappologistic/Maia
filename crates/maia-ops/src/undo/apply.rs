//! Takes a change back, or does it again. Each thing is first looked for where the change, or
//! its Undo, left it; what is somewhere else, or has something in its way, is left alone and
//! said. What could be done is what the other list gets.

use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::work::lock;
use maia_fs::tags;

use super::{Kind, Pairs, Undoing};
use crate::job::{Work, throw_away};
use crate::landing::{self, Old};
use crate::permissions::{self, Permitted};
use crate::place::Place;
use crate::rename;
use crate::transfer::{Mover, Target, make_folders};
use crate::trash::{Index, Item, NoTrash, gone};

/// Does it, and gives back as much of the change as was done.
pub(crate) fn run(work: &Work<'_>, undoing: &Undoing) -> Option<Kind> {
    let kind = &undoing.change.kind;
    work.state.items.set_total(kind.count() as u64);
    let mut hand = Hand {
        work,
        undoing,
        trash: None,
    };
    let done = if undoing.again {
        hand.again(kind)
    } else {
        hand.back(kind)
    };
    (!done.is_empty()).then_some(done)
}

struct Hand<'a> {
    work: &'a Work<'a>,
    undoing: &'a Undoing,
    /// The trash as it was at the start, read when the first thing is looked for in it.
    trash: Option<Index>,
}

impl Hand<'_> {
    /// Takes the change back, what was done last first: a folder that went after something in it
    /// has to be there again before that can go back into it.
    fn back(&mut self, kind: &Kind) -> Kind {
        match kind {
            Kind::Rename(pairs) => Kind::Rename(turned(&self.rename(&turned(pairs)))),
            Kind::Move(pairs) => Kind::Move(turned(&self.place(&turned(pairs), &[]).0)),
            Kind::MovedOver(pairs, replaced) => {
                let back = turned(&self.place(&turned(pairs), &[]).0);
                // What was there before comes back, now that its place is free.
                Kind::MovedOver(back, self.bring_back(replaced))
            }
            Kind::Sorted(pairs, folders) => {
                let back = turned(&self.place(&turned(pairs), &[]).0);
                // Innermost first. One that something else was put into stays.
                let mut gone: Vec<PathBuf> = Vec::new();
                for folder in folders.iter().rev() {
                    if std::fs::remove_dir(folder).is_ok() {
                        lock(&self.work.state.ledger).gone.push(folder.clone());
                        gone.push(folder.clone());
                    }
                }
                gone.reverse();
                Kind::Sorted(back, gone)
            }
            Kind::Created(paths) => Kind::Created(self.take_away(paths)),
            Kind::Copied(made, replaced) => {
                let swapped = self.swap(replaced);
                let gone = self.take_away(&without(made, replaced));
                Kind::Copied(joined(gone, &swapped), swapped)
            }
            Kind::Synced(made, replaced, removed) => {
                let swapped = self.swap(replaced);
                let gone = self.take_away(&without(made, replaced));
                Kind::Synced(joined(gone, &swapped), swapped, self.bring_back(removed))
            }
            Kind::Trashed(paths) => Kind::Trashed(self.bring_back(paths)),
            Kind::Replaced(paths) => Kind::Replaced(self.swap(paths)),
            Kind::Tagged(files) => Kind::Tagged(self.tag(files)),
            Kind::Permitted(files) => Kind::Permitted(self.permit(files)),
        }
    }

    /// Does it again.
    fn again(&mut self, kind: &Kind) -> Kind {
        match kind {
            Kind::Rename(pairs) => Kind::Rename(self.rename(pairs)),
            Kind::Move(pairs) => Kind::Move(self.place(pairs, &[]).0),
            Kind::MovedOver(pairs, replaced) => {
                // Only what it replaced the first time may be replaced again.
                let (done, replaced) = self.place(pairs, replaced);
                Kind::MovedOver(done, replaced)
            }
            Kind::Sorted(pairs, folders) => {
                let mut made = Vec::new();
                for folder in folders {
                    if let Err(error) = make_folders(folder, &mut made) {
                        self.work.state.problem(folder, &error);
                    }
                }
                Kind::Sorted(self.place(pairs, &[]).0, made)
            }
            Kind::Created(paths) => Kind::Created(self.untrash(paths)),
            Kind::Copied(made, replaced) => {
                let back = self.untrash(&without(made, replaced));
                let swapped = self.swap(replaced);
                Kind::Copied(joined(back, &swapped), swapped)
            }
            Kind::Synced(made, replaced, removed) => {
                let back = self.untrash(&without(made, replaced));
                let swapped = self.swap(replaced);
                Kind::Synced(joined(back, &swapped), swapped, self.trash(removed))
            }
            Kind::Trashed(paths) => Kind::Trashed(self.trash(paths)),
            Kind::Replaced(paths) => Kind::Replaced(self.swap(paths)),
            Kind::Tagged(files) => Kind::Tagged(self.tag(files)),
            Kind::Permitted(files) => Kind::Permitted(self.permit(files)),
        }
    }

    /// Goes through `paths` with `one`, says what fails, and gives back those that did not.
    fn each(
        &mut self,
        paths: &[PathBuf],
        mut one: impl FnMut(&mut Self, &Path) -> io::Result<()>,
    ) -> Vec<PathBuf> {
        let mut done = Vec::new();
        for path in paths {
            if self.work.state.stop() {
                break;
            }
            self.work.state.current_path(path);
            match one(self, path) {
                Ok(()) => done.push(path.clone()),
                Err(error) => self.work.state.problem(path, &error),
            }
            self.work.state.item_done();
        }
        done
    }

    fn rename(&self, pairs: &Pairs) -> Pairs {
        let name = |to: &PathBuf| to.file_name().map_or_else(OsString::new, OsString::from);
        let plan: Vec<_> = pairs
            .iter()
            .map(|(from, to)| (from.clone(), name(to)))
            .collect();
        rename::run(self.work, &plan)
    }

    /// Moves each to exactly where it goes, to another disk too. Something in the way is refused
    /// unless it is in `over`. Gives back those that moved, and those of `over` that were replaced.
    fn place(&self, pairs: &Pairs, over: &[PathBuf]) -> (Pairs, Vec<PathBuf>) {
        let over: HashSet<&PathBuf> = over.iter().collect();
        let mut mover = Mover::new(self.work);
        let mut place = None;
        for (from, to) in pairs {
            if self.work.state.stop() {
                break;
            }
            // Its folder may have gone since, when a merge or a tidying emptied it.
            let folder = to.parent().map_or(Ok(()), std::fs::create_dir_all);
            let target = folder.and_then(|()| match &place {
                None => Place::new(to),
                Some(place) => Place::near(place, to),
            });
            match target {
                Ok(target) => {
                    place = Some(target.clone());
                    let target = if over.contains(to) && target.taken() {
                        Target::Over(target)
                    } else {
                        Target::Exactly(target)
                    };
                    mover.go(from, &target);
                }
                Err(error) => {
                    self.work.state.problem(from, &error);
                    self.work.state.item_done();
                }
            }
        }
        mover.finish();
        let ledger = lock(&self.work.state.ledger);
        (ledger.pairs.clone(), ledger.replaced.clone())
    }

    fn trash(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let gone = throw_away(self.work, &mut self.work.trash.throwing(), paths);
        lock(&self.work.state.ledger)
            .gone
            .extend(gone.iter().cloned());
        gone
    }

    /// Takes back that `paths` were made, the last first.
    fn take_away(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let paths: Vec<PathBuf> = paths.iter().rev().cloned().collect();
        let mut gone = self.trash(&paths);
        gone.reverse();
        gone
    }

    /// Takes back that `paths` went to the trash, the last first.
    fn bring_back(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let paths: Vec<PathBuf> = paths.iter().rev().cloned().collect();
        let mut back = self.untrash(&paths);
        back.reverse();
        back
    }

    fn untrash(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let back = self.each(paths, |hand, path| {
            let item = hand.find(path)?;
            hand.work.trash.restore(&item)
        });
        self.work.trash.tell();
        let mut ledger = lock(&self.work.state.ledger);
        ledger.restored.extend(back.iter().cloned());
        back
    }

    /// Has each change places with its version in the trash.
    fn swap(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let swapped = self.each(paths, |hand, path| {
            let item = hand.find(path)?;
            let (kept, target) = (hand.work.trash.find(&item)?, Place::new(path)?);
            let old = landing::over(&kept.at, &target, hand.work.trash, &NoTrash::default())?;
            // It has left the trash, whose new entry is the other version.
            let _ = kept.forget();
            match old {
                Old::Trashed(_) => Ok(()),
                Old::Gone | Old::Ours | Old::None => Err(io::Error::other(
                    "it is back, but the newer one could not be kept",
                )),
            }
        });
        let mut ledger = lock(&self.work.state.ledger);
        ledger.restored.extend(swapped.iter().cloned());
        swapped
    }

    /// The version of `path` in the trash that belongs to this change.
    fn find(&mut self, path: &Path) -> io::Result<Item> {
        let index = self.trash.get_or_insert_with(|| self.work.trash.index());
        index
            .take_newest(path, Some(self.undoing.at))
            .ok_or_else(gone)
    }

    fn permit(&self, files: &[Permitted]) -> Vec<Permitted> {
        let done = permissions::turn(files, self.undoing.again, self.work.state);
        let paths = done.iter().map(|(path, ..)| path.clone());
        lock(&self.work.state.ledger).touched.extend(paths);
        done
    }

    fn tag(
        &mut self,
        files: &[(PathBuf, Vec<String>, Vec<String>)],
    ) -> Vec<(PathBuf, Vec<String>, Vec<String>)> {
        let mut done = Vec::new();
        for file in files {
            let (path, before, after) = file;
            let (now, to) = if self.undoing.again {
                (before, after)
            } else {
                (after, before)
            };
            match tags::exchange(path, now, to) {
                Ok(()) => done.push(file.clone()),
                Err(error) => self.work.state.problem(path, &error),
            }
            self.work.state.item_done();
        }
        let mut ledger = lock(&self.work.state.ledger);
        ledger
            .touched
            .extend(done.iter().map(|(path, ..)| path.clone()));
        done
    }
}

/// The way back: each from where it went, and the last first.
fn turned(pairs: &[(PathBuf, PathBuf)]) -> Pairs {
    let turn = |(from, to): &(PathBuf, PathBuf)| (to.clone(), from.clone());
    pairs.iter().rev().map(turn).collect()
}

fn without(paths: &[PathBuf], others: &[PathBuf]) -> Vec<PathBuf> {
    let others: HashSet<&PathBuf> = others.iter().collect();
    let rest = paths.iter().filter(|path| !others.contains(path));
    rest.cloned().collect()
}

fn joined(mut paths: Vec<PathBuf>, more: &[PathBuf]) -> Vec<PathBuf> {
    paths.extend(more.iter().cloned());
    paths
}
