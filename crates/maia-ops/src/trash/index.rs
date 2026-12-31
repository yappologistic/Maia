//! The trash by where things were, for looking up many.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use maia_base::{paths, time};

use super::Item;
use super::went::{Moment, Went};
use crate::place::Place;

/// What the trash has, by where it was, links followed.
#[derive(Debug, Default)]
pub(crate) struct Index {
    items: HashMap<PathBuf, Vec<Item>>,
    went: Went,
}

impl Index {
    pub(super) fn new(items: Vec<Item>, went: &Went) -> Self {
        let mut index = Self {
            items: HashMap::new(),
            went: went.clone(),
        };
        for item in items {
            let versions = index.items.entry(real(&item.original)).or_default();
            versions.push(item);
        }
        index
    }

    /// The version of `path` thrown away last, and by `by` when that is given: one that went
    /// later belongs to a later change. It is taken out of the index, as it is about to go.
    pub(crate) fn take_newest(&mut self, path: &Path, by: Option<SystemTime>) -> Option<Item> {
        let versions = self.items.get_mut(&real(path))?;
        // Dates count seconds. Two versions thrown away in one second are told apart by when we
        // did that or, when it was not in this run, by when each was moved, which its file's change
        // time says.
        let last = |item: &Item| {
            let times = times(&self.went, item).into_iter();
            let in_time = times.filter(|went| by.is_none_or(|by| is_by(went, by)));
            in_time.map(|went| (went.deleted, went.at)).max()
        };
        let (_, at) = versions
            .iter()
            .enumerate()
            .filter_map(|(at, item)| Some(((last(item)?, &item.file), at)))
            .max()?;
        Some(versions.swap_remove(at))
    }

    pub(crate) fn has(&self, path: &Path) -> bool {
        self.items
            .get(&real(path))
            .is_some_and(|versions| !versions.is_empty())
    }
}

/// When `item` went: each time that we threw it away, or the last one as far as the disk tells.
pub(super) fn times(went: &Went, item: &Item) -> Vec<Moment> {
    went.times(item).unwrap_or_else(|| {
        vec![Moment {
            deleted: item.deleted,
            at: moved(&item.file),
            ours: false,
        }]
    })
}

/// Whether something that `went` then had gone by `by`.
fn is_by(went: &Moment, by: SystemTime) -> bool {
    let in_time = went.at.is_none_or(|at| at <= by);
    if went.ours {
        return in_time;
    }
    match went.deleted.map(|at| at.cmp(&time::seconds(by))) {
        Some(Ordering::Less) => true,
        Some(Ordering::Greater) => false,
        Some(Ordering::Equal) | None => in_time,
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
