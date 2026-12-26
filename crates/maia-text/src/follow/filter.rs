//! The lines of a log that have a certain text in them.

use maia_base::text::Needle;

use super::Change;
use crate::lines::Lines;

/// Keeps the lines that have a text in them, in capitals or not, while others are added.
#[derive(Debug, Default)]
pub struct Filter {
    query: String,
    needle: Option<Needle>,
    /// The numbers of the lines that have it.
    found: Vec<u32>,
    /// Lines looked at.
    seen: usize,
}

impl Filter {
    /// What is looked for. Nothing when every line is shown.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Looks for something else from now on. Spaces around it do not count.
    pub fn set_query(&mut self, query: &str, lines: &Lines) {
        let query = query.trim();
        if query != self.query {
            query.clone_into(&mut self.query);
            self.needle = Needle::new(query.as_bytes(), false);
            self.start_over(lines);
        }
    }

    /// Follows the log, to be told of every change there.
    pub fn update(&mut self, change: Change, lines: &Lines) {
        let Change::Added { dropped } = change else {
            self.start_over(lines);
            return;
        };
        let kept = self
            .found
            .partition_point(|line| (*line as usize) < dropped);
        self.found.drain(..kept);
        for line in &mut self.found {
            *line -= dropped as u32;
        }
        self.seen = self.seen.saturating_sub(dropped);
        self.look(lines);
    }

    /// The line that is shown at this place, if only some are.
    pub fn line(&self, place: usize) -> Option<usize> {
        self.found.get(place).map(|line| *line as usize)
    }

    /// How many lines are shown. `None` when all of them are.
    pub fn len(&self) -> Option<usize> {
        self.needle.is_some().then_some(self.found.len())
    }

    /// Whether every line is shown.
    pub fn is_empty(&self) -> bool {
        self.needle.is_none()
    }

    fn start_over(&mut self, lines: &Lines) {
        self.found.clear();
        self.seen = 0;
        self.look(lines);
    }

    fn look(&mut self, lines: &Lines) {
        let Some(needle) = &self.needle else { return };
        // The last line that was looked at may have grown.
        let from = self.seen.saturating_sub(1);
        if self.found.last().is_some_and(|line| *line as usize == from) {
            self.found.pop();
        }
        let new =
            (from..lines.len()).filter(|line| needle.find(lines.line(*line).as_bytes()).is_some());
        self.found.extend(new.map(|line| line as u32));
        self.seen = lines.len();
    }
}
