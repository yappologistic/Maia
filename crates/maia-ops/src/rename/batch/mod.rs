//! Many names made by rules: a pattern with numbers and music tags, words replaced, letters made
//! small or large. Extensions stay.

mod rules;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::PathBuf;

use maia_base::say;

pub use self::rules::{Rules, TAG_WORDS};
use super::problem::{Problem, Seen, Taken, problems};
use super::text::Text;
use crate::music::Tags;

/// One file or folder and what it will be called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What is renamed.
    pub path: PathBuf,
    /// It is a folder: no part of its name is an extension.
    pub folder: bool,
    /// Its new name; the one it has while the rules make none.
    pub name: OsString,
    /// Why that can't be used.
    pub problem: Option<Problem>,
}

impl Row {
    /// Whether it gets another name.
    pub fn changes(&self) -> bool {
        self.path.file_name() != Some(&self.name)
    }
}

/// Things to be renamed by rules, always worked out for the rules given last.
#[derive(Clone, Debug)]
pub struct Batch {
    rows: Vec<Row>,
    rules: Rules,
    tags: Option<Vec<Option<Tags>>>,
    /// What is wrong with the expression.
    wrong: Option<String>,
    seen: Seen,
}

impl Batch {
    /// Nothing changes yet. `true` marks a folder.
    pub fn new(items: impl IntoIterator<Item = (PathBuf, bool)>) -> Self {
        let rows = items.into_iter().map(|(path, folder)| Row {
            name: path.file_name().unwrap_or_default().to_owned(),
            path,
            folder,
            problem: None,
        });
        Self {
            rows: rows.collect(),
            rules: Rules::default(),
            tags: None,
            wrong: None,
            seen: Seen::default(),
        }
    }

    /// The things, their new names and what is wrong with those.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The rules they were made by.
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Makes the names by other rules. Costs nothing when they are the same.
    pub fn set_rules(&mut self, rules: Rules, taken: &Taken<'_>) {
        if rules != self.rules {
            self.rules = rules;
            self.make(taken);
        }
    }

    /// Whether the rules want music tags that were not read yet, with
    /// [`music::read_for_names`](crate::music::read_for_names).
    pub fn wants_tags(&self) -> bool {
        self.tags.is_none() && self.rules.use_tags()
    }

    /// The tags of each thing, in the order of the rows.
    pub fn set_tags(&mut self, tags: Vec<Option<Tags>>, taken: &Taken<'_>) {
        self.tags = Some(tags);
        self.make(taken);
    }

    fn make(&mut self, taken: &Taken<'_>) {
        let maker = match self.rules.maker() {
            Ok(maker) => maker,
            Err(wrong) => {
                self.wrong = Some(wrong);
                for row in &mut self.rows {
                    row.name = row.path.file_name().unwrap_or_default().to_owned();
                    row.problem = None;
                }
                return;
            }
        };
        self.wrong = None;
        for (index, row) in self.rows.iter_mut().enumerate() {
            let old = Text::of(row.path.file_name().unwrap_or_default());
            let tags = self
                .tags
                .as_ref()
                .and_then(|tags| tags.get(index)?.as_ref());
            row.name = old.name(&maker.name(&old.text, row.folder, index, tags));
        }
        let plan = self.rows.iter().map(|row| (&*row.path, row.name.clone()));
        let found = problems(&plan.collect::<Vec<_>>(), taken, &mut self.seen);
        for (row, problem) in self.rows.iter_mut().zip(found) {
            row.problem = problem;
        }
    }

    /// How things stand, below the list, and whether that is something wrong.
    pub fn status(&self) -> (String, bool) {
        if self.wants_tags() {
            return ("Reading the music tags…".to_owned(), false);
        }
        if let Some(wrong) = &self.wrong {
            return (format!("The expression won't work: {wrong}"), true);
        }
        let problems = self.rows.iter().filter(|row| row.problem.is_some());
        let problems = problems.count();
        if problems > 0 {
            let names = say::count(problems, "name", "names");
            return (format!("{names} can't be used"), true);
        }
        match self.rows.iter().filter(|row| row.changes()).count() {
            0 => ("Nothing changes yet".to_owned(), false),
            some => (format!("{} to rename", say::number(some as u64)), false),
        }
    }

    /// Those that get another name, for [`Task::Rename`](crate::Task::Rename). None while
    /// anything is wrong or the tags are still read.
    pub fn plan(&self) -> Vec<(PathBuf, OsString)> {
        if self.wants_tags()
            || self.wrong.is_some()
            || self.rows.iter().any(|row| row.problem.is_some())
        {
            return Vec::new();
        }
        let changed = self.rows.iter().filter(|row| row.changes());
        changed
            .map(|row| (row.path.clone(), row.name.clone()))
            .collect()
    }

    /// How many characters all new names begin with alike, and end with: what tells them apart
    /// lies between. `None` when there are not several.
    pub fn alike(&self) -> Option<(usize, usize)> {
        let name = |row: &Row| row.name.to_string_lossy().into_owned();
        let (first, rest) = self.rows.split_first()?;
        let first = name(first);
        let (mut start, mut end) = (usize::MAX, usize::MAX);
        let mut shortest = first.chars().count();
        for row in rest {
            let name = name(row);
            shortest = shortest.min(name.chars().count());
            let same = |(a, b): &(char, char)| a == b;
            let pairs = name.chars().zip(first.chars());
            start = start.min(pairs.take_while(same).count());
            let pairs = name.chars().rev().zip(first.chars().rev());
            end = end.min(pairs.take_while(same).count());
        }
        // One letter is not both.
        (!rest.is_empty()).then(|| (start, end.min(shortest.saturating_sub(start))))
    }
}
