//! Permission bits, owners and groups, of one thing or of all that is in it.
//!
//! Everything is held by itself while it is worked on, by each system's own means, so that no
//! link is followed that somebody puts in its place.

mod back;

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::folder::{Folder, Names};
use rustix::fs::FileType;

pub(crate) use back::turn;

use super::super::system::held::Held;
use crate::job::state::State;
use crate::permissions::{Change, MOST_CHANGED, Permitted, Rights};
use crate::place::Place;
use crate::remove::mounted_here;

/// A folder held by itself, and the mode it is still to get.
type Later = (Held, u32);

/// A folder whose contents are being changed.
struct Level {
    folder: Folder,
    path: PathBuf,
    names: Names,
    next: usize,
    /// What the folder itself gets once all in it is done: a folder that may no longer be entered
    /// would keep us out too.
    last: Option<Later>,
}

/// Changes `top`, and with `deep` everything inside it but other disks. `failed` is told what could
/// not be, and `changed` gets what was, one more than are kept at most.
pub(crate) fn apply(
    top: &Path,
    change: &Change,
    deep: bool,
    state: &State,
    changed: &mut Vec<Permitted>,
    mut failed: impl FnMut(&Path, io::Error),
) {
    let mut levels: Vec<Level> = Vec::new();
    let first = Place::new(top)
        .and_then(|at| one(at.folder(), at.name(), change, deep, None))
        .map(|(folder, rights)| {
            note(changed, top, rights);
            folder
        })
        .and_then(|folder| folder.map(|last| Level::new(last, top)).transpose());
    match first {
        Ok(level) => levels.extend(level),
        Err(error) => return failed(top, error),
    }
    while let Some(level) = levels.last_mut() {
        if level.next >= level.names.len() || state.stop() {
            // Also when stopped: a folder is not left with rights it had only for our work.
            if let Some((folder, mode)) = level.last.take()
                && let Err(error) = set_mode(&folder, mode)
            {
                failed(&level.path, error);
            }
            levels.pop();
            continue;
        }
        let name = level.names.os(level.next);
        let path = level.path.join(name);
        level.next += 1;
        state.passing(name);
        let below = one(&level.folder, name, change, true, Some(()))
            .map(|(folder, rights)| {
                note(changed, &path, rights);
                folder
            })
            .and_then(|folder| folder.map(|last| Level::new(last, &path)).transpose());
        match below {
            Ok(level) => levels.extend(level),
            Err(error) => failed(&path, error),
        }
        state.file_done();
    }
}

/// Writes down what `path` had and has now, when that is not the same.
fn note(changed: &mut Vec<Permitted>, path: &Path, (before, after): (Rights, Rights)) {
    if before != after && changed.len() <= MOST_CHANGED {
        changed.push((path.to_path_buf(), before, after));
    }
}

impl Level {
    fn new((itself, mode): Later, path: &Path) -> io::Result<Self> {
        // By what is held open, whatever its name leads to by now.
        let folder = itself.enter()?;
        let mut names = Names::default();
        names.read(&folder)?;
        Ok(Self {
            folder,
            path: path.to_path_buf(),
            names,
            next: 0,
            last: Some((itself, mode)),
        })
    }
}

/// Changes what is called `name` in `folder`. For a folder whose contents come next, gives it
/// back with the mode it is still to get. The rights are those before and after.
fn one(
    folder: &Folder,
    name: &OsStr,
    change: &Change,
    deep: bool,
    inside: Option<()>,
) -> io::Result<(Option<Later>, (Rights, Rights))> {
    let itself = Held::of(folder, name)?;
    let (kind, before) = itself.look()?;
    if inside.is_some() && kind == FileType::Directory && itself.is_mounted() {
        return Err(mounted_here());
    }
    let [old, user, users] = before;
    let rights = |mode| {
        let owner = change.owner.unwrap_or(user);
        let group = change.group.unwrap_or(users);
        (before, [mode, owner, group])
    };
    if change.owner.is_some() || change.group.is_some() {
        itself.give(change.owner, change.group)?;
    }
    if kind == FileType::Symlink {
        // A link's own mode means nothing, and what it leads to is changed where that is.
        return Ok((None, rights(old)));
    }
    let is_folder = kind == FileType::Directory;
    let new = change.mode(old, inside.is_some() && !is_folder);
    if is_folder && deep {
        // What it gains now, what it loses at the end.
        set_mode(&itself, old | new)?;
        return Ok((Some((itself, new)), rights(new)));
    }
    set_mode(&itself, new)?;
    Ok((None, rights(new)))
}

fn set_mode(itself: &Held, mode: u32) -> io::Result<()> {
    // Looked at again, as a new owner may have turned bits off.
    if itself.look()?.1[0] == mode {
        return Ok(());
    }
    itself.set_mode(mode)
}

#[cfg(test)]
mod tests;
