//! The trash by where things were, for looking up many.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use maia_base::{paths, time};

use super::Item;
use crate::place::Place;

/// What the trash has, by where it was, links followed.
#[derive(Debug, Default)]
pub(crate) struct Index(HashMap<PathBuf, Vec<Item>>);

impl Index {
    pub(crate) fn add(&mut self, item: Item) {
        let versions = self.0.entry(real(&item.original)).or_default();
        versions.push(item);
    }

    /// The version of `path` thrown away last, and by `by` when that is given: one that went
    /// later belongs to a later change. It is taken out of the index, as it is about to go.
    pub(crate) fn take_newest(&mut self, path: &Path, by: Option<SystemTime>) -> Option<Item> {
        let versions = self.0.get_mut(&real(path))?;
        // Dates count seconds. Two versions thrown away in one second are told apart by when
        // each was moved, which its file's change time says.
        let when = |item: &Item| moved(&item.file);
        let in_time =
            |item: &Item, by: SystemTime| match item.deleted.map(|at| at.cmp(&time::seconds(by))) {
                Some(Ordering::Less) => true,
                Some(Ordering::Greater) => false,
                Some(Ordering::Equal) | None => when(item).is_none_or(|moved| moved <= by),
            };
        let (at, _) = versions
            .iter()
            .enumerate()
            .filter(|(_, item)| by.is_none_or(|by| in_time(item, by)))
            .max_by(|(_, a), (_, b)| {
                (a.deleted, when(a), &a.file).cmp(&(b.deleted, when(b), &b.file))
            })?;
        Some(versions.swap_remove(at))
    }

    pub(crate) fn has(&self, path: &Path) -> bool {
        self.0
            .get(&real(path))
            .is_some_and(|versions| !versions.is_empty())
    }
}

/// When the file at `path` was last moved or changed.
fn moved(path: &Path) -> Option<SystemTime> {
    let about = Place::new(path).and_then(|at| at.look()).ok()?;
    Some(about.changed)
}

/// `path` with the links on the way to it followed, and not one that it is itself. A link to a
/// folder on another disk would hide which disk that is, and one thing would be known by two
/// paths. Folders that are gone stay as they are called.
pub(crate) fn real(path: &Path) -> PathBuf {
    let Some((folder, name)) = path.parent().zip(path.file_name()) else {
        return path.to_owned();
    };
    let above = folder.ancestors().find_map(|above| {
        let there = paths::real(above).ok()?;
        Some(there.join(folder.strip_prefix(above).ok()?))
    });
    above.unwrap_or_else(|| folder.to_owned()).join(name)
}
