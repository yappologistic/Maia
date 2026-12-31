//! Taking changes back and doing them again: what each change was, the two lists of them, the
//! file that keeps the lists for the next run, and the work itself.
//!
//! Nothing is ever deleted by Undo: what a change made goes to the trash, what it replaced comes
//! from there, and a thing that is not where the change left it is left alone and said.

mod apply;
mod history;
mod keep;
mod stack;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::hash::Hash;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::permissions::{Permitted, Rights};

pub(crate) use apply::run;
pub use history::{Row, rows, steps_to};
pub use keep::Keeper;
pub use stack::{Made, Record, Stack, Undoing};

pub use crate::renew::Version;

fn less<T: Clone + Eq + Hash>(all: &[T], done: &[T]) -> Vec<T> {
    let done: HashSet<&T> = done.iter().collect();
    let rest = all.iter().filter(|one| !done.contains(one));
    rest.cloned().collect()
}

/// What is left of a move and of what it replaced.
fn less_moved(
    (all, over): (&Pairs, &[PathBuf]),
    (done, replaced): (&Pairs, &[PathBuf]),
    again: bool,
) -> (Pairs, Vec<PathBuf>) {
    let pairs = less(all, done);
    let mut over = less(over, replaced);
    if again {
        // What did not have to be replaced this time is done.
        let to: HashSet<&PathBuf> = pairs.iter().map(|(_, to)| to).collect();
        over.retain(|path| to.contains(path));
    }
    (pairs, over)
}

/// A change that can be taken back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// What it was: "Rename a.txt to b.txt".
    pub label: String,
    /// What it did.
    pub kind: Kind,
    /// How it left what goes to the trash when it is turned: only that goes, and not what somebody
    /// has put there or written to since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Made,
}

/// Things that went from one path to another.
pub type Pairs = Vec<(PathBuf, PathBuf)>;

/// A folder that went once all in it had moved to another, and what could be done with it.
pub type Emptied = (PathBuf, Option<Rights>);

/// What a change did, with the paths Undo needs. This is what the file has: its shape is fixed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Renamed in their folders.
    Rename(Pairs),
    /// Moved to other folders.
    Move(Pairs),
    /// These came into being.
    Created(Vec<PathBuf>),
    /// These went to the trash.
    Trashed(Vec<PathBuf>),
    /// Changed in place, each one's original in the trash.
    Replaced(Vec<PathBuf>),
    /// Moved into folders, and the folders made for them, outermost first. Those go again when
    /// nothing else is in them.
    Sorted(Pairs, Vec<PathBuf>),
    /// Copies made, and those among them that replaced something, which is in the trash.
    Copied(Vec<PathBuf>, Vec<PathBuf>),
    /// A move, and those of its new paths where something was replaced, which is in the trash.
    MovedOver(Pairs, Vec<PathBuf>),
    /// The same where folders became one, and those that had nothing left in them.
    Merged(Pairs, Vec<PathBuf>, Vec<Emptied>),
    /// Back from the trash, those among them that replaced something, and the folders that had to be
    /// made for them, outermost first.
    Restored(Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>),
    /// A sync: copies made, those among them that replaced something, and what went to the trash
    /// because the other side does not have it.
    Synced(Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>),
    /// Tags: each file with those it had and those it got.
    Tagged(Vec<(PathBuf, Vec<String>, Vec<String>)>),
    /// What may be done with them, and whose they are; folders before what is in them.
    Permitted(Vec<Permitted>),
}

impl Kind {
    /// How many files or folders it is about.
    pub fn count(&self) -> usize {
        match self {
            Self::Rename(pairs) | Self::Move(pairs) | Self::Sorted(pairs, _) => pairs.len(),
            // Those may be all that is left of it.
            Self::MovedOver(pairs, replaced) => pairs.len().max(replaced.len()),
            Self::Merged(pairs, replaced, folders) => {
                pairs.len().max(replaced.len()).max(folders.len())
            }
            Self::Created(paths)
            | Self::Trashed(paths)
            | Self::Replaced(paths)
            | Self::Copied(paths, _)
            | Self::Restored(paths, ..) => paths.len(),
            Self::Synced(made, _, removed) => made.len() + removed.len(),
            Self::Tagged(files) => files.len(),
            Self::Permitted(files) => files.len(),
        }
    }

    /// What goes to the trash when it is taken back, or done `again`.
    pub(crate) fn thrown(&self, again: bool) -> impl Iterator<Item = &PathBuf> {
        let none: &[PathBuf] = &[];
        let (one, two) = match (self, again) {
            (
                Self::Created(paths)
                | Self::Copied(paths, _)
                | Self::Restored(paths, ..)
                | Self::Synced(paths, ..),
                false,
            )
            | (
                Self::Trashed(paths)
                | Self::Copied(_, paths)
                | Self::Restored(_, paths, _)
                | Self::MovedOver(_, paths)
                | Self::Merged(_, paths, _),
                true,
            )
            | (Self::Replaced(paths), _) => (&**paths, none),
            (Self::Synced(_, replaced, removed), true) => (&**replaced, &**removed),
            _ => (none, none),
        };
        one.iter().chain(two)
    }

    /// How many paths it names, which is what keeping it costs.
    fn paths(&self) -> usize {
        match self {
            Self::Rename(pairs) | Self::Move(pairs) => 2 * pairs.len(),
            Self::Sorted(pairs, more) | Self::MovedOver(pairs, more) => {
                2 * pairs.len() + more.len()
            }
            Self::Merged(pairs, over, folders) => 2 * pairs.len() + over.len() + folders.len(),
            Self::Copied(made, replaced) => made.len() + replaced.len(),
            Self::Restored(one, two, three) => one.len() + two.len() + three.len(),
            Self::Synced(made, replaced, removed) => made.len() + replaced.len() + removed.len(),
            other => other.count(),
        }
    }

    /// What is left of it when only `done` could be taken back, or done `again`; `None` when
    /// that is nothing.
    fn without(&self, done: Option<&Self>, again: bool) -> Option<Self> {
        let Some(done) = done else {
            return Some(self.clone());
        };
        let rest = match (self, done) {
            (Self::Rename(all), Self::Rename(done)) => Self::Rename(less(all, done)),
            (Self::Move(all), Self::Move(done)) => Self::Move(less(all, done)),
            (Self::Created(all), Self::Created(done)) => Self::Created(less(all, done)),
            (Self::Trashed(all), Self::Trashed(done)) => Self::Trashed(less(all, done)),
            (Self::Replaced(all), Self::Replaced(done)) => Self::Replaced(less(all, done)),
            (Self::Tagged(all), Self::Tagged(done)) => Self::Tagged(less(all, done)),
            (Self::Permitted(all), Self::Permitted(done)) => Self::Permitted(less(all, done)),
            (Self::Sorted(all, folders), Self::Sorted(done, made)) => {
                let pairs = less(all, done);
                if pairs.is_empty() {
                    // Its folders stay when something else is in them, and that is right.
                    return None;
                }
                Self::Sorted(pairs, less(folders, made))
            }
            (Self::Copied(all, over), Self::Copied(done, swapped)) => {
                Self::Copied(less(all, done), less(over, swapped))
            }
            (Self::MovedOver(all, over), Self::MovedOver(done, replaced)) => {
                let (pairs, over) = less_moved((all, over), (done, replaced), again);
                Self::MovedOver(pairs, over)
            }
            (Self::Merged(all, over, folders), Self::Merged(done, replaced, there)) => {
                let (pairs, over) = less_moved((all, over), (done, replaced), again);
                if pairs.is_empty() && over.is_empty() {
                    // A folder that something else is in stays, as with those above.
                    return None;
                }
                Self::Merged(pairs, over, less(folders, there))
            }
            (Self::Synced(all, over, gone), Self::Synced(done, swapped, back)) => {
                Self::Synced(less(all, done), less(over, swapped), less(gone, back))
            }
            (Self::Restored(all, over, folders), Self::Restored(done, swapped, made)) => {
                let back = less(all, done);
                if back.is_empty() {
                    return None;
                }
                Self::Restored(back, less(over, swapped), less(folders, made))
            }
            // Never another kind.
            _ => return None,
        };
        (!rest.is_empty()).then_some(rest)
    }

    /// Whether there is nothing in it to take back.
    fn is_empty(&self) -> bool {
        self.paths() == 0
    }
}
