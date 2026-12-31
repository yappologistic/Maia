//! When we threw each thing away, by our own clock. A trash has whole seconds, and the clock of a
//! disk goes in steps of some milliseconds or is that of another computer. Neither tells which of
//! two versions of a file went first when one Undo follows another.
//!
//! One thing can go more than once: thrown away, put back, and thrown away again as that is taken
//! back. The change that threw it away first still means it, so it keeps every time it went.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use maia_base::meant::Meant;
use maia_base::work::lock;

use super::Item;
use crate::place::folded_path;

/// How many things are known. Past that it begins anew, and what is no longer known goes by what the
/// disk says.
const MOST: usize = 100_000;
/// How many times are known of one thing: more than there are changes that could ask for one.
const MOST_TIMES: usize = 256;

/// What went since this run began. Clones are the same.
#[derive(Clone, Debug, Default)]
pub(super) struct Went(Arc<Mutex<Known>>);

#[derive(Debug, Default)]
struct Known {
    /// What is in the trash, by where it is there: the times it went, the last one last.
    there: HashMap<PathBuf, Vec<Moment>>,
    /// What left the trash, by where it went, [`folded_path`]: a folder on the way there may have come
    /// back with another spelling. Which of those that share one is meant, the thing itself says.
    left: HashMap<PathBuf, Vec<(Meant, Vec<Moment>)>>,
}

/// One time that something went.
#[derive(Clone, Copy, Debug)]
pub(super) struct Moment {
    /// The date that the trash has.
    pub(super) deleted: Option<i64>,
    pub(super) at: Option<SystemTime>,
    /// That is by our clock, and not by the disk's.
    pub(super) ours: bool,
}

impl Went {
    /// Notes that `item` went just now.
    pub(super) fn note(&self, item: &Item) {
        let now = SystemTime::now();
        // The disk is not looked at while others wait.
        let original = folded_path(&item.original);
        let before = lock(&self.0).left.remove(&original);
        let mut before = before.unwrap_or_default();
        let is_it = |(it, _): &(Meant, _)| it.check_at(&item.file).is_ok();
        let known = before.iter().position(is_it);
        let mut times = known.map_or_else(Vec::new, |index| before.swap_remove(index).1);
        times.push(Moment {
            deleted: item.deleted,
            at: Some(now),
            ours: true,
        });
        times.drain(..times.len().saturating_sub(MOST_TIMES));
        let mut known = lock(&self.0);
        if !before.is_empty() {
            let others = known.left.entry(original).or_default();
            others.append(&mut before);
        }
        if known.there.len() >= MOST {
            known.there.clear();
        }
        known.there.insert(item.file.clone(), times);
    }

    /// Notes that what was `item` until now is at `path`, links on the way there followed. It had
    /// gone at `times`.
    pub(super) fn left(&self, item: &Item, times: Vec<Moment>, path: &Path) {
        let it = Meant::now(path.to_path_buf());
        let mut known = lock(&self.0);
        // What it changed places with may have gone meanwhile, and have its name there.
        let last = |times: &[Moment]| times.last().map(|went| went.at);
        let is_its = |there: &Vec<Moment>| last(there) == last(&times);
        if known.there.get(&item.file).is_some_and(is_its) {
            known.there.remove(&item.file);
        }
        if known.left.len() >= MOST {
            known.left.clear();
        }
        let here = known.left.entry(folded_path(path)).or_default();
        here.drain(..here.len().saturating_sub(MOST_TIMES));
        here.push((it, times));
    }

    /// The times that `item` went. None for what somebody else threw away, also under a name that
    /// something of ours had there before.
    pub(super) fn times(&self, item: &Item) -> Option<Vec<Moment>> {
        let known = lock(&self.0);
        let times = known.there.get(&item.file)?;
        let is_it = times.last()?.deleted == item.deleted;
        is_it.then(|| times.clone())
    }
}
