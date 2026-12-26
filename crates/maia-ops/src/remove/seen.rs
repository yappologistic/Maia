//! What was there before a move to another disk began, to know later what is not in the copy.

use std::ffi::{OsStr, OsString};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};

use maia_base::folder::{About, Folder, Names};

use crate::job::state::State;
use crate::place::Place;

/// How everything in a tree looked at one moment: a number for each name, made of its path, size
/// and dates.
///
/// Dates are only compared with what they were, never with a clock: a disk on the network has one
/// of its own, and the times the kernel writes lag behind the one it tells.
pub(crate) struct Seen {
    hash: RandomState,
    /// In order. Eight bytes for each file of what is moved.
    marks: Vec<u64>,
}

impl Seen {
    /// Looks at all of `at`. What it cannot look at counts as changed later.
    pub(crate) fn of(at: &Place, state: &State) -> Self {
        let mut seen = Self {
            hash: RandomState::new(),
            marks: Vec::new(),
        };
        let mut marks = Vec::new();
        walk(at, |folder, name, about| {
            marks.extend(about.map(|about| seen.mark(folder, name, about, has_others(about))));
            state.check().is_ok()
        });
        marks.sort_unstable();
        seen.marks = marks;
        seen
    }

    /// The first thing found at or below `at` that is not as it was.
    pub(super) fn first_changed(&self, at: &Place) -> Option<PathBuf> {
        walk(at, |folder, name, about| {
            about.is_some_and(|about| self.has(folder, name, about))
        })
    }

    /// Whether `name` in the folder that is open and at `path` is as it was.
    pub(super) fn is_same(&self, open: &Folder, path: &Path, name: &OsStr) -> bool {
        open.look(name)
            .is_ok_and(|about| self.has(path, name, &about))
    }

    fn has(&self, folder: &Path, name: &OsStr, about: &About) -> bool {
        // It may have had other names then that are gone by now.
        [false, true].iter().any(|&others| {
            let mark = self.mark(folder, name, about, others);
            self.marks.binary_search(&mark).is_ok()
        })
    }

    /// Taking away one of a file's names counts as a change to the file, so with several names
    /// only writing to it does.
    fn mark(&self, folder: &Path, name: &OsStr, about: &About, has_others: bool) -> u64 {
        let changed = (!has_others).then_some(about.changed);
        let (kind, size, written) = (about.kind, about.size, about.modified);
        self.hash
            .hash_one((folder.as_os_str(), name, kind, size, written, changed))
    }
}

fn has_others(about: &About) -> bool {
    about.links > 1 && !about.is_folder()
}

/// Shows `at` and all below it to `go_on`, each with the path of its folder, its name and how it
/// looks, or without that when it cannot be looked at. The path of the first that it says no to.
fn walk(
    at: &Place,
    mut go_on: impl FnMut(&Path, &OsStr, Option<&About>) -> bool,
) -> Option<PathBuf> {
    /// One folder on the way down. Only those are open, however many lie beside them.
    struct Inside {
        open: Folder,
        path: PathBuf,
        folders: Vec<OsString>,
    }
    let mut names = Names::default();
    let mut way: Vec<Inside> = Vec::new();
    let about = at.look().ok();
    if !go_on(at.folder_path(), at.name(), about.as_ref()) {
        return Some(at.path());
    }
    if !about.is_some_and(|about| about.is_folder()) {
        return None;
    }
    let mut next = Some((at.folder().enter(at.name()), at.path()));
    loop {
        if let Some((folder, path)) = next.take() {
            let read = folder.and_then(|folder| names.read(&folder).map(|()| folder));
            if let Ok(open) = read {
                let mut folders = Vec::new();
                for index in 0..names.len() {
                    let name = names.os(index);
                    let about = open.look(name).ok();
                    if !go_on(&path, name, about.as_ref()) {
                        return Some(path.join(name));
                    }
                    if about.is_some_and(|about| about.is_folder()) {
                        folders.push(name.to_owned());
                    }
                }
                way.push(Inside {
                    open,
                    path,
                    folders,
                });
            } else if !go_on(&path, OsStr::new(""), None) {
                return Some(path);
            }
        }
        let inside = way.last_mut()?;
        if let Some(name) = inside.folders.pop() {
            let open = inside.open.enter(&name);
            next = Some((open, inside.path.join(name)));
        } else {
            way.pop();
        }
    }
}
