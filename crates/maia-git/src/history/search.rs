//! What is typed to search the history, as a narrower `git log`.
//!
//! `author:`, `path:`, `since:` and `until:` become git's own options, so git never hands over
//! what they rule out. The other words are looked for in each commit's message, author, address
//! and name as the log streams in: git wants `--grep` and `--author` both to hold, so it can't
//! find a word that is in either. Every word must be found somewhere; several `author:` or
//! `path:` find any of them. A capital anywhere makes case matter.

use std::ops::Range;
use std::path::Path;

use maia_base::text::Needle;

use super::page::{Commit, Record};

/// What to look for in the history.
#[derive(Clone, Debug, Default)]
pub struct Query {
    words: Vec<Word>,
    authors: Vec<Word>,
    paths: Vec<String>,
    /// Seconds since 1970, both included.
    since: Option<i64>,
    until: Option<i64>,
    exact: bool,
}

#[derive(Clone, Debug)]
struct Word {
    text: String,
    needle: Needle,
}

impl PartialEq for Query {
    fn eq(&self, other: &Self) -> bool {
        let same = |a: &[Word], b: &[Word]| a.iter().map(|w| &w.text).eq(b.iter().map(|w| &w.text));
        same(&self.words, &other.words)
            && same(&self.authors, &other.authors)
            && self.paths == other.paths
            && (self.since, self.until) == (other.since, other.until)
    }
}

impl Query {
    /// Reads what was typed. A date that can't be understood is looked for as a word.
    pub fn parse(typed: &str, now: i64) -> Self {
        let (mut words, mut authors, mut paths) = (Vec::new(), Vec::new(), Vec::new());
        let (mut since, mut until) = (None, None);
        for word in split_words(typed) {
            let (key, value) = word.split_once(':').unwrap_or_default();
            match key.to_ascii_lowercase().as_str() {
                // Half typed: nothing yet.
                "author" | "path" | "since" | "until" if value.is_empty() => {}
                "author" => authors.push(value.to_owned()),
                "path" => paths.extend(Some(tidy_path(value)).filter(|p| !p.is_empty())),
                key @ ("since" | "until") => match maia_fs::query::bounds(value, now) {
                    Some((from, _, _)) if key == "since" => since = Some(from),
                    // An age is the end itself; a day, month or year ends just before the next.
                    Some((_, to, is_age)) => until = Some(if is_age { to } else { to - 1 }),
                    None => words.push(word),
                },
                _ => words.push(word),
            }
        }
        // A path or a date in capitals says nothing about the case of the words.
        let mut typed = words.iter().chain(&authors);
        let exact = typed.any(|word| word.chars().any(char::is_uppercase));
        let ready = |list: Vec<String>| {
            let ready = list.into_iter().filter_map(|text| {
                let needle = Needle::new(text.as_bytes(), exact)?;
                Some(Word { text, needle })
            });
            ready.collect()
        };
        Self {
            words: ready(words),
            authors: ready(authors),
            paths,
            since,
            until,
            exact,
        }
    }

    /// Whether it rules nothing out.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the words have to be looked for here.
    pub(super) fn has_words(&self) -> bool {
        !self.words.is_empty()
    }

    /// git's options for the rest, for before the `--`.
    pub(super) fn options(&self) -> Vec<String> {
        let mut options = Vec::new();
        if !self.authors.is_empty() {
            options.push("--fixed-strings".into());
            if !self.exact {
                options.push("--regexp-ignore-case".into());
            }
            options.extend(self.authors.iter().map(|a| format!("--author={}", a.text)));
        }
        options.extend(self.since.map(|at| format!("--since=@{at}")));
        options.extend(self.until.map(|at| format!("--until=@{at}")));
        options
    }

    pub(super) fn paths(&self) -> &[String] {
        &self.paths
    }

    /// Whether every word is somewhere in the commit.
    pub(super) fn finds(&self, record: &Record<'_>) -> bool {
        self.words.iter().all(|word| {
            [record.subject, record.body, record.author, record.email]
                .iter()
                .any(|part| word.needle.find(part).is_some())
                || word.starts_name(record.name())
        })
    }

    /// The places in a subject or a message that the words are in, in order.
    pub fn marks(&self, text: &str) -> Vec<Range<usize>> {
        marks(self.words.iter(), text)
    }

    /// The same in an author's name, where `author:` looks too.
    pub fn marks_in_author(&self, name: &str) -> Vec<Range<usize>> {
        marks(self.words.iter().chain(&self.authors), name)
    }

    /// How much of a commit's name was typed.
    pub fn marks_in_hash(&self, commit: Commit<'_>) -> usize {
        let typed = self.words.iter().filter(|w| w.starts_name(commit.hash()));
        typed.map(|w| w.text.len()).max().unwrap_or(0)
    }
}

impl Word {
    /// Whether it is the start of a commit's name, long enough to have been meant as one.
    fn starts_name(&self, hash: &str) -> bool {
        self.text.len() >= 4
            && hash
                .get(..self.text.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(&self.text))
    }
}

fn marks<'a>(words: impl Iterator<Item = &'a Word>, text: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = words
        .flat_map(|word| {
            let length = word.needle.len();
            let starts = word.needle.find_all(text.as_bytes());
            starts.map(move |at| at..at + length).collect::<Vec<_>>()
        })
        .collect();
    found.sort_unstable_by_key(|range| (range.start, range.end));
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in found {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

/// Words; double quotes keep spaces in one: `author:"Ada L"`, `"two words"`.
fn split_words(typed: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in typed.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            words.push(String::new());
        } else if let Some(word) = words.last_mut() {
            word.push(c);
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// A path as git takes it, from the top of the work tree.
fn tidy_path(path: &str) -> String {
    let path = path.trim_start_matches("./").trim_matches('/');
    if path == "." { "" } else { path }.to_owned()
}

/// What a search begins with when a folder below the top of the work tree is shown: that folder.
pub fn starting_text(within: &Path) -> String {
    let path = tidy_path(&crate::paths::text(within));
    if path.is_empty() {
        path
    } else if path.contains(char::is_whitespace) {
        format!("path:\"{path}\" ")
    } else {
        format!("path:{path} ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn parse(typed: &str) -> Query {
        Query::parse(typed, NOW)
    }

    #[test]
    fn what_git_can_rule_out_is_left_to_it() {
        let query = parse("author:ada path:./src/ui/ fix since:7d");
        let since = NOW - 7 * 86_400;
        assert_eq!(
            query.options(),
            [
                "--fixed-strings".to_owned(),
                "--regexp-ignore-case".into(),
                "--author=ada".into(),
                format!("--since=@{since}")
            ]
        );
        assert_eq!(query.paths(), ["src/ui"]);
        assert!(query.has_words());
        assert_eq!(parse("until:2d").until, Some(NOW - 2 * 86_400));
        let (_, next, _) = maia_fs::query::bounds("2026-03", NOW).unwrap();
        assert_eq!(parse("until:2026-03").until, Some(next - 1), "all of March");
        for nothing in ["", "  ", "author:", "path:.", "since:", "\"\""] {
            assert!(parse(nothing).is_empty(), "{nothing:?}");
        }
        assert!(parse("since:lunch").has_words(), "no date, so a word");
        assert!(!parse("Ada").options().iter().any(|o| o.contains("case")));
    }

    #[test]
    fn words_are_found_anywhere_in_a_commit() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let record = format!(
            "{hash}\x1f\x1f5\x1f\x1fAda Lovelace\x1fada@example.com\x1fAdd the engine\x1fIt weaves."
        );
        let record = Record::parse(record.as_bytes()).unwrap();
        let finds = |typed| parse(typed).finds(&record);
        for there in [
            "engine",
            "ngin",
            "weaves ada",
            "\"the engine\"",
            "0123",
            "Add",
            "example.com lovelace",
            "",
        ] {
            assert!(finds(there), "{there}");
        }
        for not in [
            "engines",
            "ADD",
            "engine loom",
            "123456",
            "012",
            "\"engine the\"",
        ] {
            assert!(!finds(not), "{not}");
        }
    }

    #[test]
    fn marks_say_where_and_never_overlap() {
        let query = parse("ab bc author:lov");
        assert_eq!(query.marks("ABC abab"), [0..3, 4..8]);
        assert_eq!(query.marks_in_author("Ada Lovelace"), vec![4..7]);
        assert_eq!(query.marks("Lovelace").len(), 0);
    }

    #[test]
    fn a_search_begins_in_the_folder_shown() {
        for (within, text) in [
            ("", ""),
            ("src/ui", "path:src/ui "),
            ("my notes", "path:\"my notes\" "),
        ] {
            assert_eq!(starting_text(Path::new(within)), text);
            assert_eq!(parse(text).paths().len(), usize::from(!text.is_empty()));
        }
    }
}
