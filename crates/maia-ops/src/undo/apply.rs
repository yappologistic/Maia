//! Takes a change back, or does it again. Each thing is first looked for where the change, or
//! its Undo, left it; what is somewhere else, or has something in its way, is left alone and
//! said. What could be done is what the other list gets.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::new_private_folder;
use maia_base::folder::About;
use maia_base::work::lock;
use maia_fs::tags;

use super::{Emptied, Kind, Pairs, Undoing};
use crate::job::{Work, is_folder, throw_away};
use crate::landing;
use crate::permissions::{self, Permitted, numbers};
use crate::place::{Place, folded_path, has_no_case, is_inside};
use crate::rename;
use crate::renew::Version;
use crate::transfer::{Mover, Target, make_folders, take_empty};
use crate::trash::{Index, Item, gone};

/// Does it, and gives back as much of the change as was done.
pub(crate) fn run(work: &Work<'_>, undoing: &Undoing) -> Option<Kind> {
    let kind = &undoing.change.kind;
    work.state.items.set_total(kind.count() as u64);
    let mut hand = Hand {
        work,
        undoing,
        left: (undoing.change.left.iter())
            .map(|(path, version)| (path.as_path(), *version))
            .collect(),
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
    /// The change's own, by path.
    left: HashMap<&'a Path, Version>,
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
                let (back, mut there) = self.place_back(pairs, replaced, &mut Parting::default());
                // What was there before comes back, now that its place is free.
                there.extend(self.bring_back(&without(replaced, &there)));
                Kind::MovedOver(back, there)
            }
            Kind::Merged(pairs, replaced, folders) => {
                // One that came with the same change, in the place of what was there, has gone back
                // by then, and what was there needs the place.
                let came: HashSet<&PathBuf> = replaced.iter().collect();
                let has_come = |(path, _): &Emptied| came.contains(path);
                let (own, folders): (Vec<_>, Vec<_>) = folders.iter().cloned().partition(has_come);
                let mut parting = Parting {
                    folders: folders.iter().map(|(path, _)| path.clone()).collect(),
                    ..Parting::default()
                };
                let (back, mut there) = self.place_back(pairs, replaced, &mut parting);
                // A folder that an empty one was in has to be there before that.
                let above: HashSet<&Path> = (folders.iter())
                    .flat_map(|(path, _)| path.ancestors().skip(1))
                    .collect();
                let mut late = without(replaced, &there);
                let is_first = |path: &mut PathBuf| {
                    above.contains(path.as_path()) && path.symlink_metadata().is_err()
                };
                let first: Vec<PathBuf> = late.extract_if(.., is_first).collect();
                there.extend(self.bring_back(&first));
                let mut parted = self.part(&folders, parting);
                parted.extend(own);
                there.extend(self.bring_back(&late));
                Kind::Merged(back, there, parted)
            }
            Kind::Sorted(pairs, folders) => {
                let mut parting = Parting::default();
                for folder in folders {
                    let alike = parting.leaving.entry(folded_path(folder)).or_default();
                    alike.push(folder.clone());
                }
                let back = turned(&self.place_in(&turned(pairs), &[], &mut parting).0);
                // One that something else was put into stays.
                let gone = self.take_empty(&without(folders, &parting.left));
                Kind::Sorted(back, joined(parting.left, &gone))
            }
            Kind::Created(paths) => Kind::Created(self.take_away(paths)),
            Kind::Copied(made, replaced) => {
                let swapped = self.swap(replaced);
                let gone = self.take_away(&without(made, replaced));
                Kind::Copied(joined(gone, &swapped), swapped)
            }
            Kind::Restored(back, replaced, folders) => {
                let swapped = self.swap(replaced);
                let gone = self.take_away(&without(back, replaced));
                Kind::Restored(joined(gone, &swapped), swapped, self.take_empty(folders))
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
            Kind::Merged(pairs, replaced, folders) => {
                // Each at the latest when something takes its place, or takes the folder it is in
                // along.
                let mut parting = Parting::default();
                let ends = pairs.iter().flat_map(|(from, to)| [from, to]);
                let ends: HashSet<PathBuf> = ends.map(|path| folded_path(path)).collect();
                let mut outer_first: Vec<_> = folders.iter().map(|(path, _)| path).collect();
                outer_first.sort_by_key(|path| path.components().count());
                for folder in outer_first {
                    let place = folded_path(folder);
                    for at in place.ancestors().filter(|at| ends.contains(*at)) {
                        let inside = parting.leaving.entry(at.to_path_buf()).or_default();
                        inside.push(folder.clone());
                    }
                }
                let (done, replaced) = self.place_in(pairs, replaced, &mut parting);
                let is_gone = |(path, _): &Emptied| parting.went.contains(path);
                let (mut gone, rest): (Vec<_>, Vec<_>) = folders.iter().cloned().partition(is_gone);
                gone.extend(self.merge(&rest));
                Kind::Merged(done, replaced, gone)
            }
            Kind::Sorted(pairs, folders) => {
                // Each when something goes into it: until then a file may have its name.
                let mut parting = Parting::default();
                let done = self.place_in(pairs, &[], &mut parting).0;
                Kind::Sorted(done, joined(parting.made, &self.make_all(folders)))
            }
            Kind::Created(paths) => Kind::Created(self.untrash(paths)),
            Kind::Copied(made, replaced) => {
                let back = self.untrash(&without(made, replaced));
                let swapped = self.swap(replaced);
                Kind::Copied(joined(back, &swapped), swapped)
            }
            Kind::Restored(back, replaced, folders) => {
                let made = self.make_all(folders);
                let back = self.untrash(&without(back, replaced));
                let swapped = self.swap(replaced);
                Kind::Restored(joined(back, &swapped), swapped, made)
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

    fn make_all(&self, folders: &[PathBuf]) -> Vec<PathBuf> {
        let mut made = Vec::new();
        for folder in folders {
            if let Err(error) = make_folders(folder, &mut made, |at| std::fs::create_dir(at)) {
                self.work.state.problem(folder, &error);
            }
        }
        made
    }

    fn take_empty(&self, folders: &[PathBuf]) -> Vec<PathBuf> {
        let gone = take_empty(folders);
        lock(&self.work.state.ledger).gone.extend_from_slice(&gone);
        gone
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

    /// Has each of `pairs` go back, the last first, and in their turn those of `replaced` that
    /// something goes back into or comes out of: they have to be there again first. Gives back the
    /// pairs that went, and those.
    fn place_back(
        &mut self,
        pairs: &Pairs,
        replaced: &[PathBuf],
        folders: &mut Parting,
    ) -> (Pairs, Vec<PathBuf>) {
        let replaced: HashSet<&PathBuf> = replaced.iter().collect();
        let pairs = &as_if_before(pairs, &replaced);
        // Before which of them something has to be there: what left it or went into it before it was
        // replaced. A disk may take two spellings for one. Where it does not, one more comes back in its turn.
        let (mut breaks, mut into) = (Vec::new(), HashSet::new());
        // What came to one place later found it free: the first had gone on.
        let mut came = HashSet::new();
        for (at, (from, to)) in pairs.iter().enumerate() {
            let (inside, over) = (folded_path(from), folded_path(to));
            let is_needed = inside.starts_with(&over) || into.contains(&over);
            let is_first = came.insert(to);
            if is_needed && is_first && replaced.contains(to) {
                breaks.push(at);
            }
            for path in [inside, over] {
                for folder in path.ancestors().skip(1) {
                    if !into.insert(folder.to_path_buf()) {
                        break;
                    }
                }
            }
        }
        let mut there = Vec::new();
        let mut rest = pairs.as_slice();
        for at in breaks.into_iter().rev() {
            let (before, now) = rest.split_at(at);
            let Some(((from, to), later)) = now.split_first() else {
                continue;
            };
            if is_inside(from, to) {
                self.place_in(&turned(later), &[], folders);
                if self.work.state.stop() {
                    break;
                }
                match self.one_inside(from, to) {
                    Ok(()) => there.push(to.clone()),
                    Err(error) => self.work.state.problem(to, &error),
                }
                self.work.state.item_done();
            } else {
                let done = self.place_in(&turned(now), &[], folders).0;
                if done.iter().any(|(from, _)| from == to) {
                    there.extend(self.bring_back(std::slice::from_ref(to)));
                }
            }
            rest = before;
        }
        (turned(&self.place_in(&turned(rest), &[], folders).0), there)
    }

    /// Moves each to exactly where it goes, to another disk too. Something in the way is refused
    /// unless it is in `over`. Gives back those that moved, and those of `over` that were replaced.
    fn place(&self, pairs: &Pairs, over: &[PathBuf]) -> (Pairs, Vec<PathBuf>) {
        self.place_in(pairs, over, &mut Parting::default())
    }

    /// The same, also into folders that are to be made again.
    fn place_in(
        &self,
        pairs: &Pairs,
        over: &[PathBuf],
        folders: &mut Parting,
    ) -> (Pairs, Vec<PathBuf>) {
        let over: HashSet<&PathBuf> = over.iter().collect();
        let mut mover = Mover::new(self.work);
        let mut place = None;
        for (from, to) in pairs {
            if self.work.state.stop() {
                break;
            }
            mover.make_way(to);
            for at in [from, to] {
                // What goes from there itself may be another than the one meant.
                let inside = folders.leaving_at(at, at == to);
                if !inside.is_empty() {
                    mover.finish_below(at);
                    place = None;
                    let gone = self.take_empty(&inside);
                    folders.went.extend(gone.iter().cloned());
                    folders.left.extend(gone);
                }
            }
            // Its folder may have gone since, when a merge or a tidying emptied it.
            let folder = to.parent().map_or(Ok(()), |at| folders.make(at));
            let target = folder.and_then(|()| match &place {
                None => Place::new(to),
                Some(place) => Place::near(place, to),
            });
            match target {
                Ok(target) => {
                    place = Some(target.clone());
                    if over.contains(to)
                        && let Err(error) = self.is_ours(to)
                    {
                        self.work.state.problem(to, &error);
                        self.work.state.item_done();
                        continue;
                    }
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

    /// Puts back what took the place of the very folder it was in: that has to be there again first.
    fn one_inside(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        let (item, at) = (self.find(to)?, Place::new(to)?);
        let aside = at.part_for(at.name());
        at.move_to(&aside)?;
        let back = self.work.trash.restore(&item);
        back.and_then(|()| aside.move_to(&Place::new(from)?))
            .map_err(|error| landing::back(&aside, &at, error))?;
        let mut ledger = lock(&self.work.state.ledger);
        ledger.pairs.push((to.to_path_buf(), from.to_path_buf()));
        ledger.restored.push(to.to_path_buf());
        Ok(())
    }

    /// Makes the folders that are not there yet, and gives all of them the rights they had, now that
    /// everything is in them: they may be to read only. Gives back those that are there.
    fn part(&self, folders: &[Emptied], mut parting: Parting) -> Vec<Emptied> {
        let mut outer_first = folders.to_vec();
        outer_first.sort_by_key(|(path, _)| path.components().count());
        outer_first.retain(|(path, _)| {
            let made = match parting.make(path) {
                Ok(()) if !is_folder(path) => Err(io::ErrorKind::AlreadyExists.into()),
                made => made,
            };
            made.inspect_err(|error| self.work.state.problem(path, error))
                .is_ok()
        });
        let made: HashSet<&PathBuf> = parting.made.iter().collect();
        let rights = |(path, was): &Emptied| {
            let was = was.filter(|_| made.contains(path))?;
            let now = About::at(path).ok()?.rights?;
            Some((path.clone(), was, numbers(now)))
        };
        let rights: Vec<Permitted> = outer_first.iter().filter_map(rights).collect();
        permissions::turn(&rights, false, self.work.state);
        lock(&self.work.state.ledger).folders = parting.made;
        outer_first
    }

    /// Takes the folders away again that nothing is left in, and gives those back.
    fn merge(&self, folders: &[Emptied]) -> Vec<Emptied> {
        let mut inner_first = folders.to_vec();
        inner_first.sort_by_key(|(path, _)| Reverse(path.components().count()));
        inner_first.retain(|(path, _)| std::fs::remove_dir(path).is_ok());
        let gone = inner_first.iter().map(|(path, _)| path.clone());
        lock(&self.work.state.ledger).gone.extend(gone);
        inner_first
    }

    fn trash(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let mut ours = paths.to_vec();
        ours.retain(|path| {
            let is_ours = self.is_ours(path);
            if let Err(error) = &is_ours {
                self.work.state.problem(path, error);
                self.work.state.item_done();
            }
            is_ours.is_ok()
        });
        let gone = throw_away(self.work, &mut self.work.trash.throwing(), &ours);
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

    /// Has each change places with its version in the trash: those that came to one place one after
    /// the other too, the last first when that is taken back.
    fn swap(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let mut paths = paths.to_vec();
        if !self.undoing.again {
            paths.reverse();
        }
        // By their folded path. What is there after the first time is by us.
        let mut turned: HashMap<PathBuf, PathBuf> = HashMap::new();
        let mut swapped = self.each(&paths, |hand, path| {
            let place = folded_path(path);
            let is_again = (turned.get(&place)).is_some_and(|before| is_inside(path, before));
            if !is_again {
                hand.is_ours(path)?;
            }
            let item = hand.find(path)?;
            let _replaced = hand.work.archives.replacing(&[path]);
            hand.work.trash.exchange(&item, path)?;
            turned.insert(place, path.to_path_buf());
            Ok(())
        });
        if !self.undoing.again {
            swapped.reverse();
        }
        let mut ledger = lock(&self.work.state.ledger);
        ledger.restored.extend(swapped.iter().cloned());
        swapped
    }

    /// An error when what is at `path` is not what the change left there: somebody put something else
    /// there, or went on working in it, and that may be nowhere else.
    fn is_ours(&self, path: &Path) -> io::Result<()> {
        let Some(was) = self.left.get(path) else {
            return Ok(());
        };
        match Place::new(path).and_then(|place| place.look()) {
            Ok(now) if !was.is_still(&now) => Err(io::Error::other(
                "it was changed or replaced since then, so it was left where it is",
            )),
            // What is not there is said by whoever wants it.
            _ => Ok(()),
        }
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

/// Folders that became one with others, on the way to be two again.
#[derive(Default)]
struct Parting {
    folders: HashSet<PathBuf>,
    /// Those made by now, and folders above them, each before what is in it.
    made: Vec<PathBuf>,
    /// Those that go when nothing is in them any more, at the latest when something goes to or from
    /// a path that is the key here, a [`folded_path`]; and those that went for that.
    leaving: HashMap<PathBuf, Vec<PathBuf>>,
    left: Vec<PathBuf>,
    went: HashSet<PathBuf>,
}

impl Parting {
    /// Those leaving that are in the way of what goes from or to `path`, or would go along.
    fn leaving_at(&self, path: &Path, itself: bool) -> Vec<PathBuf> {
        if self.leaving.is_empty() {
            return Vec::new();
        }
        let there = self.leaving.get(&folded_path(path)).into_iter().flatten();
        there
            .filter(|folder| (itself || *folder != path) && !self.went.contains(*folder))
            .cloned()
            .collect()
    }

    /// Sees to it that there is a folder at `path`.
    fn make(&mut self, path: &Path) -> io::Result<()> {
        make_folders(path, &mut self.made, |at| {
            if self.folders.contains(at) {
                // Open to us alone, until it has the rights it had.
                new_private_folder(at)
            } else {
                std::fs::create_dir(at)
            }
        })
    }
}

/// The pairs as if what left a folder together with the one of `replaced` that took its place had
/// left it before that. Each of them came out of the old one, which was still held, and has to go
/// back into that one.
fn as_if_before(pairs: &Pairs, replaced: &HashSet<&PathBuf>) -> Pairs {
    let mut sorted = Vec::with_capacity(pairs.len());
    let mut rest = pairs.as_slice();
    while let Some((first, later)) = rest.split_first() {
        let (from, to) = first;
        let mut together = 0;
        if replaced.contains(to) {
            let place = folded_path(to);
            let is_below = |from: &Path| {
                let path = folded_path(from);
                path != place
                    && path.starts_with(&place)
                    && (from.starts_with(to) || has_no_case(to))
            };
            if is_below(from) {
                together = later.iter().take_while(|(from, _)| is_below(from)).count();
            }
        }
        let (old, others) = later.split_at(together);
        sorted.extend_from_slice(old);
        sorted.push(first.clone());
        rest = others;
    }
    sorted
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
