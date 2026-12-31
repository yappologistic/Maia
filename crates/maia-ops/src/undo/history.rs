//! The changes as a list to look at: those Redo can do again on top, the next one lowest, then
//! those Undo can take back, the newest first.
//!
//! Taking one back takes back everything after it first, in order, as pressing Undo that many
//! times would. Out of order, a file could go back to where a later change needs it gone.

use std::time::SystemTime;

use maia_base::{say, the_bin, time};

use super::Kind;
use super::stack::{Entry, Stack};

/// One change in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What it was: "Rename a.txt to b.txt".
    pub label: String,
    /// "Renamed · 1 item", with "Undone · " before it for one that Redo does again.
    pub detail: String,
    /// When it was made, or taken back.
    pub when: SystemTime,
    /// Redo does it again.
    pub undone: bool,
}

impl Row {
    /// When, as the listing says it by the pattern chosen there; of today only the time, as
    /// every row would say "Today" otherwise.
    pub fn clock(&self, pattern: &str) -> String {
        let at = time::seconds(self.when);
        if pattern.is_empty() && time::local_day(at) == time::local_day(time::now()) {
            let at = time::local(at);
            format!("{:02}:{:02}", at.hour, at.minute)
        } else {
            time::date(at, pattern)
        }
    }
}

/// The rows, from the top.
pub fn rows(stack: &Stack) -> Vec<Row> {
    let row = |entry: &Entry, undone: bool| {
        let count = say::count(entry.change.kind.count(), "item", "items");
        let before = if undone { "Undone · " } else { "" };
        Row {
            label: entry.change.label.clone(),
            detail: format!("{before}{} · {count}", what(&entry.change.kind)),
            when: entry.at,
            undone,
        }
    };
    let redo = stack.redo.iter().map(|entry| row(entry, true));
    let undo = stack.undo.iter().rev().map(|entry| row(entry, false));
    redo.chain(undo).collect()
}

/// What choosing the row at `index` takes: whether Redo or Undo, and how many times. `None` past
/// the end.
pub fn steps_to(stack: &Stack, index: usize) -> Option<(bool, usize)> {
    let redo = stack.redo.len();
    match index.checked_sub(redo) {
        None => Some((true, redo - index)),
        Some(back) if back < stack.undo.len() => Some((false, back + 1)),
        Some(_) => None,
    }
}

fn what(kind: &Kind) -> &'static str {
    match kind {
        Kind::Rename(_) => "Renamed",
        Kind::Move(_) => "Moved",
        Kind::Created(_) | Kind::Restored(..) => "Made",
        Kind::Trashed(_) => concat!("Moved to ", the_bin!()),
        Kind::Replaced(_) => "Changed in place",
        Kind::Sorted(..) => "Sorted into folders",
        Kind::Copied(..) => "Copied, replacing",
        Kind::MovedOver(..) => "Moved, replacing",
        Kind::Merged(..) => "Moved, merging folders",
        Kind::Synced(..) => "Synced",
        Kind::Tagged(_) => "Tags changed",
        Kind::Permitted(_) => "Permissions changed",
    }
}
