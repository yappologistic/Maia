//! Finding text in what a shell printed, while it prints more.

use std::time::{Duration, Instant};

use maia_base::say;
use maia_base::text::Needle;

use crate::screen::Screen;
use crate::screen::read::Span;

/// Matches that are kept: the newest. Past it the count ends in a plus.
pub const MOST_MATCHES: usize = 10_000;

/// The least time between two searches while output streams in.
const REST: Duration = Duration::from_millis(250);

/// A search of what a shell printed. A new query starts at the newest match, the one nearest
/// the prompt, and later output leaves the match shown on the text it was on.
#[derive(Debug, Default)]
pub struct Search {
    query: String,
    matches: Vec<Span>,
    current: usize,
    /// What the matches were found in.
    found: Option<Found>,
}

#[derive(Debug)]
struct Found {
    query: String,
    changes: u64,
    alternate: bool,
    at: Instant,
}

impl Search {
    /// What is searched for.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Searches for something else, from the next view on. A capital letter makes case matter.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
    }

    /// All matches, oldest first.
    pub fn matches(&self) -> &[Span] {
        &self.matches
    }

    /// The match shown.
    pub fn current(&self) -> Option<Span> {
        self.matches.get(self.current).copied()
    }

    /// The matches on rows `first..end`, each with whether it is the one shown.
    pub fn on_rows(&self, first: u64, end: u64) -> impl Iterator<Item = (Span, bool)> + '_ {
        // They are in order and apart, so those that end on the first row or later are together.
        let from = self.matches.partition_point(|found| found.to.row < first);
        let matches = self
            .matches
            .iter()
            .enumerate()
            .skip(from)
            .take_while(move |(_, found)| found.from.row < end);
        matches.map(|(index, found)| (*found, index == self.current))
    }

    /// Which match is shown, and of how many; empty while nothing is searched for.
    pub fn count(&self) -> String {
        match self.matches.len() {
            _ if self.query.is_empty() => String::new(),
            0 => "No matches".to_owned(),
            count => {
                let more = if count >= MOST_MATCHES { "+" } else { "" };
                format!(
                    "{} of {}{more}",
                    say::number(self.current as u64 + 1),
                    say::number(count as u64)
                )
            }
        }
    }

    /// Goes to the next match, or the one before; past the last comes the first. Returns it, to
    /// be scrolled to.
    pub(crate) fn step(&mut self, forward: bool) -> Option<Span> {
        let last = self.matches.len().checked_sub(1)?;
        self.current = match (forward, self.current) {
            (true, current) if current >= last => 0,
            (true, current) => current + 1,
            (false, 0) => last,
            (false, current) => current - 1,
        };
        self.current()
    }

    /// Searches again when the query or the text changed.
    pub(crate) fn update(&mut self, screen: &Screen, now: Instant) -> Updated {
        let mut is_new = true;
        if let Some(found) = &self.found {
            is_new = found.query != self.query || found.alternate != screen.is_alternate();
            if !is_new && found.changes == screen.changes() {
                return Updated::Same;
            }
            let since = now.saturating_duration_since(found.at);
            if !is_new && since < REST {
                return Updated::Later(REST.saturating_sub(since));
            }
        }
        let before = self.current().filter(|_| !is_new);
        self.matches = Needle::typed(&self.query)
            .map(|needle| screen.find(&needle, MOST_MATCHES))
            .unwrap_or_default();
        self.found = Some(Found {
            query: self.query.clone(),
            changes: screen.changes(),
            alternate: screen.is_alternate(),
            at: now,
        });
        let last = self.matches.len().saturating_sub(1);
        self.current = match before {
            Some(before) => self
                .matches
                .partition_point(|found| found.from < before.from)
                .min(last),
            None => last,
        };
        self.current()
            .filter(|_| is_new)
            .map_or(Updated::Same, Updated::Show)
    }
}

/// What came of looking whether a search has to run again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Updated {
    /// Nothing the view has to follow.
    Same,
    /// There is new text to search, in a while.
    Later(Duration),
    /// This match is to be scrolled to.
    Show(Span),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::Emulator;
    use crate::screen::Size;

    /// Another screen is another text: it is searched at once and from its newest match.
    #[test]
    fn a_search_starts_over_on_the_alternate_screen() {
        let mut emulator = Emulator::new(Size {
            columns: 20,
            rows: 5,
        });
        emulator.feed(b"one one one");
        let mut search = Search::default();
        search.set_query("one");
        let now = Instant::now();
        assert!(matches!(
            search.update(&emulator.screen, now),
            Updated::Show(_)
        ));
        search.step(true);
        assert_eq!(search.count(), "1 of 3");
        emulator.feed(b"\x1b[?1049hone one");
        assert!(matches!(
            search.update(&emulator.screen, now),
            Updated::Show(_)
        ));
        assert_eq!(search.count(), "2 of 2");
        assert_eq!(search.update(&emulator.screen, now), Updated::Same);
    }
}
