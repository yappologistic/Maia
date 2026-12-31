//! What Undo can take back and Redo can do again, the newest of each last.

use std::collections::{HashSet, VecDeque};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use super::{Change, Kind, Version};

/// The most changes each list holds. Older ones go: nobody steps back a hundred times, and each
/// may name thousands of files.
pub(super) const MOST: usize = 100;

/// A change and when it was made, or taken back. Shared with the thread that writes the lists,
/// so that writing them copies nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// Tells it from every other, in the file and in other windows too.
    pub(super) id: u64,
    pub(super) change: Arc<Change>,
    pub(super) at: SystemTime,
    /// It is what an Undo or Redo left undone of a change.
    is_rest: bool,
    /// The files it made in the place of others, as they were then. Turned once more, those need
    /// not be kept.
    pub(super) made: Made,
}

/// Files, and which version of each it is.
pub type Made = Vec<(PathBuf, Version)>;

impl Entry {
    pub(super) fn new(change: Change, at: SystemTime) -> Self {
        Self {
            id: fresh_id(),
            change: Arc::new(change),
            at,
            is_rest: false,
            made: Made::new(),
        }
    }
}

/// One that no other window makes: it is random.
fn fresh_id() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// A change to be taken back or done again, as the task of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undoing {
    /// The change.
    pub change: Change,
    /// When it was made, or taken back. A version of a file that went to the trash later is not
    /// the one it is about.
    pub at: SystemTime,
    /// Do it again instead of taking it back.
    pub again: bool,
}

/// What a job adds to the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    /// Something new was done. What was undone before it can't be done again.
    New(Change),
    /// As much of a change as could be taken back, for Redo; none when nothing could.
    Undone(Option<Change>),
    /// As much of a change as could be done again, for Undo.
    Redone(Option<Change>),
    /// The change was not looked at, as the job was cancelled before its turn came.
    Untried,
    /// Files were changed in place, and these are the new ones. With no change, the newest one was
    /// carried further, and one Undo still goes back to what is in the trash.
    Renewed(Option<Change>, Made),
}

/// The change that is being taken back or, `again`, done again.
#[derive(Clone, Debug)]
struct UnderWay {
    entry: Entry,
    again: bool,
    /// The numbers of those that came onto the list of Undo since. By number and not by time, as
    /// clocks are set back.
    newer: Vec<u64>,
}

/// Both lists.
#[derive(Clone, Debug, Default)]
pub struct Stack {
    pub(super) undo: VecDeque<Entry>,
    pub(super) redo: VecDeque<Entry>,
    /// The next waits for what comes of it.
    under_way: Option<UnderWay>,
    /// The number of the last one when it was put back as it was.
    untried: Option<u64>,
    /// Those that left the lists because of what was done, for other windows that have them too.
    pub(super) gone: Vec<u64>,
    /// Counts every change to the lists, for the file that keeps them.
    pub(super) generation: u64,
}

impl Stack {
    /// Adds what a job did. What it could not take back, or do again, stays where it was, to be
    /// tried once more.
    pub fn record(&mut self, record: Record) {
        let entry = |change| Entry::new(change, SystemTime::now());
        self.generation += 1;
        match record {
            Record::New(change) => {
                self.add_new(entry(change));
            }
            Record::Renewed(Some(change), made) => {
                let entry = entry(change);
                let new: HashSet<&PathBuf> = match &entry.change.kind {
                    Kind::Replaced(paths) => paths.iter().collect(),
                    _ => HashSet::new(),
                };
                let is_new = |(path, _): &(PathBuf, Version)| new.contains(path);
                let (made, carried) = made.into_iter().partition(is_new);
                self.carry_on(carried);
                self.add_new(Entry { made, ..entry });
            }
            Record::Renewed(None, made) => self.carry_on(made),
            Record::Untried => {
                if let Some(was) = self.under_way.take() {
                    // Other windows know the old number as one that is gone.
                    let id = fresh_id();
                    self.untried = Some(id);
                    self.put_back(Entry { id, ..was.entry }, was.again, &was.newer);
                }
            }
            Record::Undone(change) => {
                self.keep_rest(change.as_ref());
                if let Some(change) = change {
                    add(&mut self.redo, entry(change));
                }
            }
            Record::Redone(change) => {
                self.keep_rest(change.as_ref());
                if let Some(change) = change {
                    add(&mut self.undo, entry(change));
                }
            }
        }
    }

    /// Files that the last change of them made were made anew from that: it is what goes back to
    /// what they were at first, and has to know them as they are now.
    fn carry_on(&mut self, made: Made) {
        let paths: HashSet<&PathBuf> = made.iter().map(|(path, _)| path).collect();
        let is_theirs = |entry: &&mut Entry| match &entry.change.kind {
            Kind::Replaced(all) => all.iter().any(|path| paths.contains(path)),
            _ => false,
        };
        let Some(entry) = self.undo.iter_mut().rev().find(is_theirs) else {
            return;
        };
        // Not what another window knows of it any more.
        let old = std::mem::replace(&mut entry.id, fresh_id());
        self.gone.push(old);
        entry.made.retain(|(path, _)| !paths.contains(path));
        entry.made.extend(made);
        let newer = self.under_way.iter_mut().flat_map(|it| &mut it.newer);
        newer.filter(|id| **id == old).for_each(|id| *id = entry.id);
    }

    /// Adds something that was done now, after which nothing can be done again.
    fn add_new(&mut self, entry: Entry) {
        self.gone.extend(self.redo.drain(..).map(|entry| entry.id));
        if let Some(under_way) = &mut self.under_way {
            under_way.newer.push(entry.id);
        }
        add(&mut self.undo, entry);
    }

    /// Puts an entry that was under way where it was: below what is `newer`. One of Redo goes when
    /// there is such, as all others of that list did.
    fn put_back(&mut self, entry: Entry, again: bool, newer: &[u64]) {
        if again {
            if newer.is_empty() {
                add(&mut self.redo, entry);
            }
            return;
        }
        let is_newer = |it: &Entry| newer.contains(&it.id);
        let at = self.undo.iter().position(is_newer);
        self.undo.insert(at.unwrap_or(self.undo.len()), entry);
        cap(&mut self.undo);
    }

    /// Another window took these back, did them again, or did something after which they can't
    /// be. True when one was here.
    pub(super) fn forget(&mut self, gone: &HashSet<u64>) -> bool {
        let before = self.undo.len() + self.redo.len();
        for list in [&mut self.undo, &mut self.redo] {
            list.retain(|entry| !gone.contains(&entry.id));
        }
        self.undo.len() + self.redo.len() != before
    }

    /// Puts back what is left of the change under way when `done` of it is done. A rest of which
    /// nothing could be done the second time goes: it would be in the way of all that is older.
    fn keep_rest(&mut self, done: Option<&Change>) {
        let Some(was) = self.under_way.take() else {
            return;
        };
        let UnderWay {
            entry,
            again,
            newer,
        } = was;
        if entry.is_rest && done.is_none() {
            return;
        }
        let rest = entry
            .change
            .kind
            .without(done.map(|done| &done.kind), again);
        let Some(kind) = rest else { return };
        let change = Arc::new(Change {
            label: entry.change.label.clone(),
            kind,
            left: entry.change.left.clone(),
        });
        let rest = Entry {
            id: fresh_id(),
            change,
            is_rest: true,
            ..entry
        };
        self.put_back(rest, again, &newer);
    }

    /// The newest change, to be taken back by a job whose record then has to come here. `None`
    /// when there is none, or while another is under way.
    pub fn undo(&mut self) -> Option<Undoing> {
        self.take(false)
    }

    /// The change taken back last, to be done again. As [`undo`](Self::undo).
    pub fn redo(&mut self) -> Option<Undoing> {
        self.take(true)
    }

    fn take(&mut self, again: bool) -> Option<Undoing> {
        if self.under_way.is_some() {
            return None;
        }
        let list = if again {
            &mut self.redo
        } else {
            &mut self.undo
        };
        let entry = list.pop_back()?;
        self.gone.push(entry.id);
        self.untried = None;
        self.generation += 1;
        let mut change = Change::clone(&entry.change);
        // Of two for one file the last counts: they may have been turned once more since.
        change.left.extend(entry.made.iter().cloned());
        let undoing = Undoing {
            change,
            at: entry.at,
            again,
        };
        self.under_way = Some(UnderWay {
            entry,
            again,
            newer: Vec::new(),
        });
        Some(undoing)
    }

    /// Whether one is being taken back or done again right now.
    pub fn is_under_way(&self) -> bool {
        self.under_way.is_some()
    }

    /// Whether the last Undo, or with `again` Redo, left something of a change that the next one
    /// would go on with.
    pub fn has_rest(&self, again: bool) -> bool {
        let list = if again { &self.redo } else { &self.undo };
        list.back()
            .is_some_and(|entry| entry.is_rest || self.untried == Some(entry.id))
    }

    /// What Undo would take back.
    pub fn next_undo(&self) -> Option<&Change> {
        self.undo.back().map(|entry| &*entry.change)
    }

    /// What Redo would do again.
    pub fn next_redo(&self) -> Option<&Change> {
        self.redo.back().map(|entry| &*entry.change)
    }

    /// What the newest change made in the place of just these files, if it did. Turning pictures
    /// again then needs no second Undo: their originals are in the trash already.
    pub fn just_replaced(&self, paths: &[PathBuf]) -> Made {
        let newest = self.undo.back();
        let newest = newest.filter(|entry| match &entry.change.kind {
            Kind::Replaced(last) => last == paths,
            _ => false,
        });
        newest.map_or_else(Made::new, |entry| entry.made.clone())
    }

    /// Puts what the last run left under what was done since this one began. A change made since
    /// leaves nothing to do again.
    pub(super) fn restore(&mut self, mut undo: VecDeque<Entry>, redo: VecDeque<Entry>) {
        let fresh = !self.undo.is_empty();
        undo.append(&mut self.undo);
        cap(&mut undo);
        self.undo = undo;
        if !fresh && self.redo.is_empty() {
            self.redo = redo;
        } else {
            self.gone.extend(redo.into_iter().map(|entry| entry.id));
        }
        self.generation += 1;
    }
}

fn add(list: &mut VecDeque<Entry>, entry: Entry) {
    list.push_back(entry);
    cap(list);
}

fn cap(list: &mut VecDeque<Entry>) {
    list.drain(..list.len().saturating_sub(MOST));
}
