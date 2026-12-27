//! Finding and replacing in a text that is shown.

use std::ops::Range;

use maia_base::say;
use maia_base::text::Needle;

/// Matches found in one text. Past it, the count says "+".
pub const MOST_MATCHES: usize = 50_000;

/// The index after `at`, or the one before, of `count` in a ring.
pub(crate) fn round(at: usize, count: usize, forward: bool) -> usize {
    let step = if forward { 1 } else { count.saturating_sub(1) };
    (at + step).checked_rem(count).unwrap_or(0)
}

/// What is looked for, and where it is.
#[derive(Clone, Debug, Default)]
pub struct Finder {
    query: String,
    /// Where each match begins, in order. They are all as long as the query.
    starts: Vec<u32>,
    current: usize,
    /// The version of the text that was searched.
    searched: Option<u64>,
    /// The query is a new one: its first match is to be shown.
    is_new: bool,
}

impl Finder {
    /// What is looked for.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Looks for something else from now on.
    pub fn set_query(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.searched = None;
            self.is_new = true;
        }
    }

    /// Searches `text`, unless this `version` of it was searched already. Small letters match
    /// capitals too, a query with a capital only itself. Of a new query the first match is the
    /// current one; in a text that changed it is the one where the old one was, or the next.
    ///
    /// `true` when the current match should be brought into view.
    pub fn update(&mut self, text: &str, version: u64) -> bool {
        if self.searched == Some(version) {
            return false;
        }
        self.searched = Some(version);
        let is_new = std::mem::take(&mut self.is_new);
        let near = self.current().map_or(0, |found| found.start);
        self.starts.clear();
        if let Some(needle) = Needle::typed(&self.query) {
            let found = needle.find_all(text.as_bytes()).take(MOST_MATCHES);
            self.starts.extend(found.map(|start| start as u32));
        }
        self.current = if is_new { 0 } else { self.first_from(near) };
        is_new && !self.starts.is_empty()
    }

    fn first_from(&self, byte: usize) -> usize {
        let at = self
            .starts
            .partition_point(|&start| (start as usize) < byte);
        if at < self.starts.len() { at } else { 0 }
    }

    /// How many there are, [`MOST_MATCHES`] at most.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Whether nothing was found.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    fn bytes(&self, start: u32) -> Range<usize> {
        start as usize..start as usize + self.query.len()
    }

    /// The bytes of the match that was gone to.
    pub fn current(&self) -> Option<Range<usize>> {
        self.starts
            .get(self.current)
            .map(|&start| self.bytes(start))
    }

    /// The matches that touch these bytes, and whether each is the current one.
    pub fn within(&self, bytes: Range<usize>) -> impl Iterator<Item = (Range<usize>, bool)> {
        let from = bytes
            .start
            .saturating_sub(self.query.len().saturating_sub(1));
        let first = self
            .starts
            .partition_point(|&start| (start as usize) < from);
        let rest = self.starts.iter().enumerate().skip(first);
        rest.take_while(move |(_, start)| (**start as usize) < bytes.end)
            .map(|(at, &start)| (self.bytes(start), at == self.current))
    }

    /// Goes to the next match or the one before, round the ends.
    pub fn step(&mut self, forward: bool) {
        self.current = round(self.current, self.starts.len(), forward);
    }

    /// "3 of 12", or that there is none. Nothing without a query.
    pub fn count(&self) -> String {
        if self.query.is_empty() {
            return String::new();
        }
        let count = say::number(self.starts.len() as u64);
        match self.starts.len() {
            0 => "No matches".to_owned(),
            MOST_MATCHES => format!("{} of {count}+", self.current + 1),
            _ => format!("{} of {count}", self.current + 1),
        }
    }

    /// Replaces the current match in the text that was searched last. Gives the bytes of what
    /// stands there now, and moves on to the match after it.
    pub fn replace(&mut self, text: &mut String, with: &str) -> Option<Range<usize>> {
        let found = self.current()?;
        text.get(found.clone())?;
        text.replace_range(found.clone(), with);
        let new = found.start..found.start + with.len();
        // Not into the replacement, which may have the query in it.
        self.starts = vec![new.end as u32];
        self.current = 0;
        self.searched = None;
        Some(new)
    }

    /// Replaces every match, also those past [`MOST_MATCHES`], and says how many there were.
    pub fn replace_all(&mut self, text: &mut String, with: &str) -> usize {
        let Some(needle) = Needle::typed(&self.query) else {
            return 0;
        };
        let mut out = String::with_capacity(text.len());
        let (mut done, mut count) = (0, 0);
        for start in needle.find_all(text.as_bytes()) {
            out.push_str(text.get(done..start).unwrap_or_default());
            out.push_str(with);
            done = start + needle.len();
            count += 1;
        }
        if count > 0 {
            out.push_str(text.get(done..).unwrap_or_default());
            *text = out;
            self.searched = None;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finder(query: &str, text: &str) -> Finder {
        let mut finder = Finder::default();
        finder.set_query(query);
        finder.update(text, 0);
        finder
    }

    #[test]
    fn matches_are_found_and_stepped_through() {
        let mut text = "fn main() {\n    let Main = 1;\n}\n".to_owned();
        let mut finder = Finder::default();
        finder.set_query("main");
        assert!(finder.update(&text, 1), "a new query shows its first match");
        assert!(!finder.update(&text, 1));
        assert_eq!(
            (finder.current(), finder.count().as_str()),
            (Some(3..7), "1 of 2")
        );
        finder.step(true);
        assert_eq!(finder.current(), Some(20..24));
        finder.step(true);
        assert_eq!(finder.count(), "1 of 2", "past the last comes the first");
        finder.step(false);
        text.insert_str(0, "// main\n");
        text.push_str("main again");
        assert!(
            !finder.update(&text, 2),
            "text that changed does not scroll"
        );
        assert_eq!(
            (finder.current(), finder.count().as_str()),
            (Some(28..32), "3 of 4")
        );
        finder.set_query("Main");
        finder.update(&text, 2);
        assert_eq!(
            (finder.current(), finder.len()),
            (Some(28..32), 1),
            "a capital matches itself"
        );
        // What was the last one is gone: it begins at the first again.
        assert!(!finder.update("Main -", 3));
        assert_eq!(finder.current(), Some(0..4));
        finder.set_query("nothing");
        assert!(!finder.update(&text, 4));
        assert_eq!(finder.count(), "No matches");
        finder.step(true);
        assert_eq!(finder.current(), None);
        assert_eq!(Finder::default().count(), "");
    }

    #[test]
    fn matches_do_not_overlap() {
        let found = |query, text| -> Vec<_> { finder(query, text).starts };
        assert_eq!(found("xa", "aXa xa XA"), [1, 4, 7]);
        assert_eq!(found("aa", "aaaa"), [0, 2]);
    }

    #[test]
    fn a_line_shows_the_matches_that_touch_it() {
        let finder = finder("ab", "ab ab ab ab");
        let within = |bytes| {
            finder
                .within(bytes)
                .map(|(found, _)| found.start)
                .collect::<Vec<_>>()
        };
        assert_eq!(within(0..11), [0, 3, 6, 9]);
        assert_eq!(within(4..7), [3, 6]);
        assert_eq!(within(5..6), [0; 0]);
        assert!(finder.within(0..3).next().unwrap().1);
    }

    #[test]
    fn replacing_goes_on_after_what_was_put_in() {
        let mut text = "one two one two one".to_owned();
        let mut finder = finder("one", &text);
        finder.step(true);
        assert_eq!(finder.replace(&mut text, "one and one"), Some(8..19));
        assert_eq!(text, "one two one and one two one");
        finder.update(&text, 1);
        assert_eq!(finder.current(), Some(24..27));
        assert_eq!(finder.replace_all(&mut text, "1"), 4);
        assert_eq!(text, "1 two 1 and 1 two 1");
        finder.update(&text, 2);
        assert_eq!(finder.replace(&mut text, "x"), None);
        assert_eq!(finder.replace_all(&mut text, "x"), 0);
    }

    /// Replacing is one pass over the text, however many matches there are.
    #[test]
    fn many_matches_are_counted_up_to_a_bound() {
        let mut text = "a,".repeat(400_000);
        let mut finder = finder("a", &text);
        assert_eq!(finder.count(), "1 of 50,000+");
        let begun = std::time::Instant::now();
        assert_eq!(finder.replace_all(&mut text, "bcd"), 400_000);
        assert!(begun.elapsed().as_secs() < 2, "{:?}", begun.elapsed());
        assert!(text.len() == 1_600_000 && text.ends_with("bcd,"));
    }
}
