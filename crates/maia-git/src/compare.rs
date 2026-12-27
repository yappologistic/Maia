//! Two branches or commits compared: the commits each has that the other doesn't. The files
//! that differ are those of [`Between`], since the two split or between the two directly.

use std::io;

use maia_base::say;

use crate::commit::Between;
use crate::git::{Git, settled};
use crate::history::{Commit, FORMAT, Page, Row, records};
use crate::repository::{Repository, odd};

/// Commits listed for each side. The count says how many there are.
const SHOWN: usize = 200;
/// What git may say about that many.
const MOST_OUTPUT: usize = 64 << 20;

/// Whether the two are taken as they are named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Order {
    /// The first is the old side.
    AsNamed,
    /// Of two on one line of history the older is the old side, whichever was named first.
    OlderFirst,
}

/// What the files are compared from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Since {
    /// Where the two split: what the new side adds, as a pull request shows it.
    TheSplit,
    /// The old side as it is.
    TheOldSide,
}

/// One side of a comparison.
#[derive(Debug)]
pub struct Side {
    /// Its commit's full name.
    pub hash: String,
    /// How many commits only this side has.
    pub count: usize,
    commits: Page,
}

impl Side {
    /// The commits only this side has, newest first; the first two hundred.
    pub fn commits(&self) -> impl Iterator<Item = Commit<'_>> {
        (0..self.commits.len()).filter_map(|at| self.commits.get(at))
    }

    /// "3 commits only on topic", over its list. `name` is what it was called.
    pub fn heading(&self, name: &str) -> String {
        match self.count {
            0 => format!("Nothing only on {name}"),
            count => format!("{} only on {name}", say::count(count, "commit", "commits")),
        }
    }
}

/// Two sides compared.
#[derive(Debug)]
pub struct Comparison {
    /// The old side.
    pub old: Side,
    /// The new side.
    pub new: Side,
    /// Where they split; `None` when they have no history in common.
    split: Option<String>,
    /// The two were swapped, so that the older is the old side.
    pub is_swapped: bool,
}

impl Comparison {
    /// The new side, or the old one.
    pub fn side(&self, is_new: bool) -> &Side {
        if is_new { &self.new } else { &self.old }
    }

    /// The commit where the two split; `None` when they have no history in common.
    pub fn split(&self) -> Option<&str> {
        self.split.as_deref()
    }

    /// Whether comparing since the split is another thing than comparing the two directly.
    pub fn has_split(&self) -> bool {
        self.split.as_ref().is_some_and(|at| *at != self.old.hash)
    }

    /// What the files are compared between.
    pub fn between(&self, since: Since) -> Between {
        let old = match (since, &self.split) {
            (Since::TheSplit, Some(split)) => split,
            _ => &self.old.hash,
        };
        Between::two(old, &self.new.hash)
    }
}

/// Compares two branches, tags or commits. Blocks: for a worker.
pub fn compare(
    repository: &Repository,
    old: &str,
    new: &str,
    order: Order,
) -> io::Result<Comparison> {
    let git = Git::open(repository)?;
    let commit = |name: &str| {
        let found = git.commit(name)?;
        found.ok_or_else(|| odd(format!("git doesn't know {name}")))
    };
    let (mut old, mut new) = (commit(old)?, commit(new)?);
    let split = git.line(["merge-base", &old, &new])?;
    let is_swapped = order == Order::OlderFirst && old != new && split.as_ref() == Some(&new);
    if is_swapped {
        std::mem::swap(&mut old, &mut new);
    }
    let both = format!("{old}...{new}");
    let counts = git.line(["rev-list", "--count", "--left-right", &both, "--"])?;
    let counts = counts.unwrap_or_default();
    let mut counts = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
    let mut count = || counts.next().unwrap_or(0);
    let (old_count, new_count) = (count(), count());
    Ok(Comparison {
        old: Side {
            commits: only(&git, &old, &new)?,
            count: old_count,
            hash: old.clone(),
        },
        new: Side {
            commits: only(&git, &new, &old)?,
            count: new_count,
            hash: new,
        },
        split,
        is_swapped,
    })
}

/// The commits that `with` has and `without` lacks.
fn only(git: &Git, with: &str, without: &str) -> io::Result<Page> {
    let tool = git.read()?.most_output(MOST_OUTPUT).args([
        "log",
        "-z",
        "--topo-order",
        "--no-color",
        "--decorate=full",
        "--encoding=UTF-8",
        FORMAT,
        &format!("-n{SHOWN}"),
        with,
        &format!("^{without}"),
        "--",
    ]);
    let mut page = Page::default();
    for record in records(&settled(tool.run()?)?) {
        page.push(&record, Row::default());
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changed::ChangedFile;
    use crate::commit::files_between;
    use crate::testing::Fixture;

    /// `topic` with two commits of its own, `main` with one.
    fn branches() -> Fixture {
        let at = Fixture::new();
        at.commit("a.txt", "a\n", "Start");
        at.git(&["checkout", "-qb", "topic"]);
        at.commit("b.txt", "b\n", "First on topic");
        at.commit("c.txt", "c\n", "Second on topic");
        at.git(&["checkout", "-q", "main"]);
        at.commit("d.txt", "d\n", "On main");
        at
    }

    fn subjects(side: &Side) -> Vec<&str> {
        side.commits().map(Commit::subject).collect()
    }

    #[test]
    fn each_side_has_its_own_commits() {
        let at = branches();
        let repository = at.repository();
        let of = |old, new| compare(&repository, old, new, Order::OlderFirst).unwrap();
        let both = of("main", "topic");
        assert_eq!(subjects(&both.old), ["On main"]);
        assert_eq!(subjects(&both.new), ["Second on topic", "First on topic"]);
        assert_eq!((both.old.count, both.new.count), (1, 2));
        assert_eq!(both.new.heading("topic"), "2 commits only on topic");
        assert!(both.has_split() && !both.is_swapped);
        assert_eq!(both.split(), Some(&*at.git(&["rev-parse", "main~1"])));
        let files = |since| {
            let files = files_between(&repository, &both.between(since))
                .unwrap()
                .files;
            let shown: Vec<String> = files.iter().map(ChangedFile::shown).collect();
            shown.join(" ")
        };
        assert_eq!(files(Since::TheSplit), "b.txt c.txt");
        assert_eq!(files(Since::TheOldSide), "b.txt c.txt d.txt");
    }

    #[test]
    fn two_on_one_line_are_put_older_first() {
        let at = branches();
        let repository = at.repository();
        let line = compare(&repository, "topic", "topic~1", Order::OlderFirst).unwrap();
        assert!(line.is_swapped && !line.has_split());
        assert_eq!((line.old.count, line.new.count), (0, 1));
        assert_eq!(line.old.heading("topic~1"), "Nothing only on topic~1");
        let named = compare(&repository, "topic", "topic~1", Order::AsNamed).unwrap();
        assert!(!named.is_swapped && named.old.count == 1);
    }

    #[test]
    fn nothing_in_common_and_unknown_names_are_no_trouble() {
        let at = branches();
        at.git(&["checkout", "-q", "--orphan", "lone"]);
        at.commit("e.txt", "e\n", "Alone");
        let repository = at.repository();
        let apart = compare(&repository, "main", "lone", Order::OlderFirst).unwrap();
        assert!(!apart.has_split());
        assert_eq!(apart.split(), None);
        assert_eq!(
            apart.between(Since::TheSplit),
            apart.between(Since::TheOldSide)
        );
        let error = compare(&repository, "main", "--all", Order::AsNamed).unwrap_err();
        assert_eq!(error.to_string(), "git doesn't know --all");
    }
}
