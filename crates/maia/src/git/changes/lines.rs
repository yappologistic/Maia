//! Going through the lines of a change with the keyboard, to stage some of them.

use maia_git::diff::LineKind;
use rune::Tx;

use super::Changes;
use crate::git::diff::Row;
use crate::panels::Id;

impl Changes {
    fn is_changed(&self, line: usize) -> bool {
        let diff = self.work_diff().map(|shown| &shown.diff);
        let line = diff.and_then(|diff| diff.lines().get(line));
        line.is_some_and(|line| line.kind != LineKind::Same)
    }

    /// The lines that were added or removed, in order.
    fn changed_lines(&self) -> Vec<usize> {
        let count = self.laid.as_ref().and_then(|_| self.work_diff());
        let count = count.map_or(0, |shown| shown.diff.lines().len());
        (0..count).filter(|&line| self.is_changed(line)).collect()
    }

    /// Moves the keyboard to another changed line. With `picks` the lines on the way are picked
    /// too. False when there are no lines to go through.
    pub(super) fn step_line(&mut self, id: Id, down: bool, picks: bool, tx: &mut Tx) -> bool {
        let lines = self.changed_lines();
        let now = self.line;
        let next = match now {
            Some(now) if down => lines.iter().find(|&&line| line > now),
            Some(now) => lines.iter().rfind(|&&line| line < now),
            None => lines.first(),
        };
        let Some(next) = next.copied().or(now) else {
            return false;
        };
        if picks && let Some((list, path)) = self.at.clone() {
            let has_picked = self.shown().is_some_and(|open| open.picked().is_some());
            if let Some(now) = now.filter(|_| !has_picked) {
                self.page.pick(list, &path, now, false);
            }
            self.page.pick(list, &path, next, true);
        }
        self.line = Some(next);
        let has = |row: &Row| match row {
            Row::Hunk(_) => false,
            Row::Line(line) => *line == next,
            Row::Pair(old, new) => *old == Some(next) || *new == Some(next),
        };
        let rows = self.laid.as_ref().map_or(&[][..], |laid| &laid.rows);
        if let Some(row) = rows.iter().position(has) {
            tx.scroll_into_view_in(self.change_key(id), row.to_string());
        }
        true
    }

    /// Picks the line the keyboard is at, or lets go of it.
    pub(super) fn pick_line(&mut self) {
        if let (Some(line), Some((list, path))) = (self.line, self.at.clone()) {
            self.page.pick(list, &path, line, false);
        }
    }

    /// The hunk the keyboard is in.
    pub(super) fn hunk_at(&self) -> Option<usize> {
        let line = self.line?;
        let mut hunks = self.work_diff()?.diff.hunks().iter();
        hunks.position(|hunk| hunk.lines.contains(&line))
    }

    /// Keeps the keyboard about where it was when the change was read anew.
    pub(super) fn stay_at_line(&mut self) {
        if let Some(was) = self.line {
            let lines = self.changed_lines();
            let next = lines.iter().find(|&&line| line >= was).or(lines.last());
            self.line = next.copied();
        }
    }
}
