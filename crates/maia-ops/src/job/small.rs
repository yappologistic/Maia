//! The jobs that need few words: links, empty files and folders, what is pasted, the trash and
//! deleting, permissions, and what an administrator does.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use maia_base::meant::Meant;
use maia_base::work::lock;

use super::Work;
use crate::administrator::Errand;
use crate::landing;
use crate::permissions;
use crate::place::{Place, valid};
use crate::remove;
use crate::trash::{AT_ONCE, Item, Throwing};

/// Goes through `things` with `one`, says what fails, and gives back the paths of the rest.
pub(super) fn each_of<T>(
    work: &Work<'_>,
    things: &[T],
    path: impl Fn(&T) -> &Path,
    mut one: impl FnMut(&T) -> io::Result<()>,
) -> Vec<PathBuf> {
    let mut done = Vec::new();
    for thing in things {
        if work.state.stop() {
            break;
        }
        let path = path(thing);
        work.state.current_path(path);
        match one(thing) {
            Ok(()) => done.push(path.to_path_buf()),
            Err(error) => work.state.problem(path, &error),
        }
        work.state.item_done();
    }
    done
}

/// Folders that went with all that was in them. In a tree a folder can be chosen and also what is
/// in it, which is then not missing but has gone along.
#[derive(Default)]
pub(crate) struct Along(HashSet<PathBuf>);

impl Along {
    /// Notes that the folder at `path` went. Not for a link to one: what is behind it stays.
    pub(crate) fn add(&mut self, path: &Path) {
        self.0.insert(path.to_path_buf());
    }

    /// Whether `path` was in one of them and nothing is there now.
    pub(crate) fn has(&self, path: &Path) -> bool {
        self.holds(path) && gone(path)
    }

    /// Whether `path` was in one of them.
    pub(crate) fn holds(&self, path: &Path) -> bool {
        !self.0.is_empty() && path.ancestors().skip(1).any(|above| self.0.contains(above))
    }
}

/// Whether there is a folder at `path` itself, and not a link to one.
pub(crate) fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|about| about.is_dir())
}

/// Puts `paths` in the trash, and gives those that went.
pub(crate) fn throw_away(
    work: &Work<'_>,
    throwing: &mut Throwing<'_>,
    paths: &[PathBuf],
) -> Vec<PathBuf> {
    let mut done = Vec::new();
    let mut along = Along::default();
    for some in paths.chunks(AT_ONCE) {
        let Some(first) = some.first() else { break };
        if work.state.stop() {
            break;
        }
        work.state.current_path(first);
        for (path, thrown) in some.iter().zip(throwing.put_all(some)) {
            match thrown {
                Ok(item) => {
                    if is_folder(&item.file) {
                        along.add(path);
                    }
                    done.push(path.clone());
                }
                Err(_) if along.has(path) => {}
                Err(error) => work.state.problem(path, &error),
            }
            work.state.item_done();
        }
    }
    done
}

/// Puts `items` back from the trash, `over` what has their place by now or else beside it.
pub(super) fn restore(work: &Work<'_>, items: &[Item], over: bool) {
    let back = |item: &Item| restore_one(work, item, over);
    // A folder before what left it earlier, which would otherwise make one in its place.
    let mut outer_first = items.to_vec();
    outer_first.sort_by_key(|item| item.original.components().count());
    let done = each_of(work, &outer_first, |item| &item.original, back);
    work.trash.tell();
    let mut ledger = lock(&work.state.ledger);
    // The trash shows them no more.
    ledger.gone = items
        .iter()
        .filter(|item| done.contains(&item.original))
        .map(|item| item.file.clone())
        .collect();
    ledger.restored = done;
}

/// Deletes `items` from the trash for good.
pub(super) fn purge(work: &Work<'_>, items: &[(Item, Meant)]) {
    let one = |(item, meant): &(Item, Meant)| {
        meant.check()?;
        work.trash.purge(item)
    };
    let done = each_of(work, items, |(item, _)| &item.file, one);
    work.trash.tell();
    lock(&work.state.ledger).gone = done;
}

/// Puts `item` back where it was. With `over` what is there by now goes to the trash first, and
/// comes back when the rest fails.
fn restore_one(work: &Work<'_>, item: &Item, over: bool) -> io::Result<()> {
    if !over || !Place::new(&item.original).is_ok_and(|place| place.taken()) {
        return work.trash.restore(item);
    }
    let old = work.trash.put(&item.original)?;
    if let Err(error) = work.trash.restore(item) {
        // It says why the first failed; what is still in the trash can be seen there.
        let _ = work.trash.restore(&old);
        return Err(error);
    }
    lock(&work.state.ledger)
        .replaced
        .push(item.original.clone());
    Ok(())
}

pub(super) fn delete(work: &Work<'_>, things: &[Meant]) {
    work.state
        .files
        .set_total(crate::measure::size_of(things, work.state.cancel_signal()).files);
    let mut along = Along::default();
    for thing in things {
        if work.state.stop() {
            break;
        }
        let path = thing.path();
        work.state.current_path(path);
        if along.has(path) {
            work.state.item_done();
            continue;
        }
        let is_folder = is_folder(path);
        let gone = thing
            .check()
            .and_then(|()| Place::new(path))
            .map_err(|error| crate::copy::Failure::at(path, error))
            .and_then(|place| remove::everything(&place, work.state));
        match gone {
            Ok(()) => {
                if is_folder {
                    along.add(path);
                }
                lock(&work.state.ledger).gone.push(path.to_path_buf());
            }
            Err(failure) => work.fail(path, &failure),
        }
        work.state.item_done();
    }
}

pub(super) fn link(work: &Work<'_>, targets: &[PathBuf], into: &Path, plain: bool) {
    for target in targets {
        let mut name = target.file_name().unwrap_or_default().to_owned();
        if !plain {
            name.push(" (link)");
        }
        let made = Place::new(&into.join(&name)).and_then(|to| {
            let part = to.part_for(&name);
            part.folder().new_link(part.name(), target)?;
            landing::beside(&part, &to, &name).inspect_err(|_| {
                let _ = part.unlink();
            })
        });
        finish_new(work, target, made);
    }
}

/// Makes something empty called `name`, or the next that is free.
pub(super) fn create(
    work: &Work<'_>,
    folder: &Path,
    name: &OsString,
    make: impl Fn(&Path) -> io::Result<()>,
) {
    let wanted = folder.join(name);
    let place = valid(name).and_then(|_| Place::new(&wanted));
    let made = place.and_then(|to| {
        // Made where it goes: something empty has no half, and folders on some shared disks may
        // be made but not renamed.
        for _ in 0..100 {
            let free = maia_base::files::free_name(folder, to.name());
            match make(&free) {
                Ok(()) => return to.near(&free),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    });
    finish_new(work, &wanted, made);
}

pub(super) fn paste(work: &Work<'_>, into: &Path, name: &OsStr, bytes: &[u8]) {
    let wanted = into.join(name);
    let place = valid(name).and_then(|_| Place::new(&wanted));
    let made = place.and_then(|to| {
        let part = to.part_for(name);
        let mut file = part.folder().new_file(part.name())?;
        let written = file.write_all(bytes);
        drop(file);
        let landed = written.and_then(|()| landing::beside(&part, &to, name));
        landed.inspect_err(|_| {
            // Half a picture is worse than none.
            let _ = part.unlink();
        })
    });
    finish_new(work, &wanted, made);
}

pub(super) fn change_permissions(
    work: &Work<'_>,
    paths: &[PathBuf],
    change: &permissions::Change,
    deep: bool,
) {
    let state = work.state;
    if deep {
        let size = crate::measure::size_of(paths, state.cancel_signal());
        state.files.set_total(size.files);
    }
    let mut changed = Vec::new();
    for path in paths {
        if state.stop() {
            break;
        }
        state.current_path(path);
        permissions::apply(path, change, deep, state, &mut changed, |failed, error| {
            state.problem_of(path, failed, &error);
        });
        lock(&state.ledger).touched.push(path.clone());
        state.item_done();
    }
    if changed.len() <= permissions::MOST_CHANGED {
        lock(&state.ledger).rights = changed;
    }
}

pub(super) fn administrator(work: &Work<'_>, errand: &Errand) {
    let failed = errand.run(work.tools, work.state.cancel_signal()).err();
    let mut ledger = lock(&work.state.ledger);
    // Looked at also after a failure: some of it may have been done.
    match errand {
        Errand::Copy(_, folder) => ledger.touched.push(folder.join("x")),
        Errand::Move(paths, folder) => {
            ledger.touched.push(folder.join("x"));
            ledger
                .gone
                .extend(paths.iter().filter(|path| gone(path)).cloned());
        }
        Errand::Delete(things) => {
            let paths = things.iter().map(Meant::path);
            let gone = paths.filter(|path| gone(path));
            ledger.gone.extend(gone.map(Path::to_path_buf));
        }
        Errand::NewFolder(path) | Errand::NewFile(path) => ledger.touched.push(path.clone()),
        Errand::Rename(from, to) if failed.is_none() => {
            ledger.gone.push(from.clone());
            ledger.touched.push(to.clone());
        }
        Errand::Rename(..) => {}
        Errand::Permissions { paths, .. } => ledger.touched.extend(paths.iter().cloned()),
    }
    drop(ledger);
    if let Some(error) = failed {
        work.state.problem(Path::new(&errand.what()), &error);
    }
    work.state.item_done();
}

fn gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

fn finish_new(work: &Work<'_>, wanted: &Path, made: io::Result<Place>) {
    match made {
        Ok(place) => {
            let pair = (wanted.to_path_buf(), place.path());
            lock(&work.state.ledger).pairs.push(pair);
        }
        Err(error) => work.state.problem(wanted, &error),
    }
    work.state.item_done();
}
