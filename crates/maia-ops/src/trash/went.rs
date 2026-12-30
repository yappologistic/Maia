//! When we threw each thing away, by our own clock. A trash has whole seconds, and the clock of a
//! disk goes in steps of some milliseconds or is that of another computer. Neither tells which of
//! two versions of a file went first when one Undo follows another.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use maia_base::work::lock;

use super::Item;

/// How many things are known. Past that it begins anew, and what is no longer known goes by what the
/// disk says.
const MOST: usize = 100_000;

/// What went since this run began, by where it is in the trash. Clones are the same.
#[derive(Clone, Debug, Default)]
pub(super) struct Went(Arc<Mutex<HashMap<PathBuf, Moment>>>);

/// The date that the trash has, and ours.
type Moment = (Option<i64>, SystemTime);

impl Went {
    /// Notes that `item` went just now.
    pub(super) fn note(&self, item: &Item) {
        let mut all = lock(&self.0);
        if all.len() >= MOST {
            all.clear();
        }
        all.insert(item.file.clone(), (item.deleted, SystemTime::now()));
    }

    /// When `item` went. None for what somebody else threw away, also under a name that something of
    /// ours had there before.
    pub(super) fn when(&self, item: &Item) -> Option<SystemTime> {
        let all = lock(&self.0);
        let (deleted, at) = all.get(&item.file)?;
        (*deleted == item.deleted).then_some(*at)
    }
}
