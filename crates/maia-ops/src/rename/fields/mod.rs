//! Names typed where they are listed, one or many at once: what is typed goes into every name at
//! its own caret.

mod field;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::hash::BuildHasher;
use std::path::{Path, PathBuf};

use maia_base::names;
use maia_base::time;

pub use self::field::Field;
use super::Case;
use super::problem::{Problem, Seen, Taken, problems};

/// One key's worth of editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Backspace: the selection, else what is before the caret.
    Backspace {
        /// A whole word.
        word: bool,
    },
    /// Delete: the selection, else what is after the caret.
    Delete {
        /// A whole word.
        word: bool,
    },
    /// The left arrow.
    Left {
        /// By a whole word.
        word: bool,
        /// Selecting on the way.
        select: bool,
    },
    /// The right arrow.
    Right {
        /// By a whole word.
        word: bool,
        /// Selecting on the way.
        select: bool,
    },
    /// To the start of the name.
    Home {
        /// Selecting on the way.
        select: bool,
    },
    /// To the end of the name.
    End {
        /// Selecting on the way.
        select: bool,
    },
    /// Selects all of the name.
    SelectAll,
    /// Selects the next part: the name without its extension, all of it, the extension.
    NextPart,
}

/// Something that can be put into each name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Insert {
    /// 1, 2, 3 in the order listed, as wide as the last one: 01 of 12.
    Number,
    /// Today, as 2026-02-28.
    Today,
    /// The day the file was made, where its disk knows.
    Created,
    /// The day the file was last changed.
    Modified,
    /// The name of its folder.
    Folder,
    /// Six letters and digits by chance.
    Unique,
    /// The name it had.
    Original,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Stem,
    Whole,
    Extension,
}

/// The names being typed.
#[derive(Clone, Debug)]
pub struct Fields {
    all: Vec<Field>,
    part: Part,
    /// What is wrong with them, until one changes.
    problems: Option<Vec<Option<Problem>>>,
    seen: Seen,
}

impl Fields {
    /// Fields for these files and folders, `true` for a folder, with the names selected up to
    /// their extensions.
    pub fn new(items: impl IntoIterator<Item = (PathBuf, bool)>) -> Self {
        let fields = items
            .into_iter()
            .map(|(path, folder)| Field::new(path, folder));
        Self {
            all: fields.collect(),
            part: Part::Stem,
            problems: None,
            seen: Seen::default(),
        }
    }

    /// The fields, in the order given.
    pub fn all(&self) -> &[Field] {
        &self.all
    }

    fn each(&mut self, edit: impl FnMut(&mut Field)) {
        self.problems = None;
        self.all.iter_mut().for_each(edit);
    }

    /// Does what a key does, in every field.
    pub fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Backspace { word } => self.each(|field| field.backspace(word)),
            Edit::Delete { word } => self.each(|field| field.delete(word)),
            Edit::Left { word, select } => self.each(|field| field.left(word, select)),
            Edit::Right { word, select } => self.each(|field| field.right(word, select)),
            Edit::Home { select } => self.each(|field| field.go(0, select)),
            Edit::End { select } => self.each(|field| field.go(usize::MAX, select)),
            Edit::SelectAll => self.each(|field| field.select(0, usize::MAX)),
            Edit::NextPart => {
                self.part = match self.part {
                    Part::Stem => Part::Whole,
                    Part::Whole => Part::Extension,
                    Part::Extension => Part::Stem,
                };
                let part = self.part;
                self.each(|field| {
                    let stem = field.stem_end();
                    match part {
                        Part::Stem => field.select(0, stem),
                        Part::Whole => field.select(0, usize::MAX),
                        Part::Extension => field.select(stem + 1, usize::MAX),
                    }
                });
            }
        }
    }

    /// Types `text`, over what is selected. What no name can have is left out.
    pub fn insert(&mut self, text: &str) {
        self.each(|field| {
            field.insert(text);
        });
    }

    /// Pastes `text`: one line into every name, or a line into each. When there are not as many
    /// lines as names, the error says so and those there are have been pasted.
    ///
    /// # Errors
    ///
    /// "Pasted 3 lines into 5 names".
    pub fn paste(&mut self, text: &str) -> Result<(), String> {
        let lines = text.lines().count();
        if lines <= 1 {
            self.insert(text);
            return Ok(());
        }
        let mut each = text.lines();
        self.each(|field| {
            if let Some(line) = each.next() {
                field.insert(line);
            }
        });
        let names = self.all.len();
        if lines == names {
            Ok(())
        } else {
            Err(format!("Pasted {lines} lines into {names} names"))
        }
    }

    /// What is selected in each name, or all of it, a line each.
    pub fn copy(&self) -> String {
        let lines: Vec<String> = self.all.iter().map(Field::selected_or_all).collect();
        lines.join("\n")
    }

    /// As [`copy`](Self::copy), and takes away what was selected.
    pub fn cut(&mut self) -> String {
        let text = self.copy();
        self.each(|field| {
            field.delete_selection();
        });
        text
    }

    /// Puts every caret at the character `at`, as a click there does.
    pub fn click(&mut self, at: usize, select: bool) {
        self.each(|field| field.go(at, select));
    }

    /// Puts something into each name and selects it there. The dates are read from the disk.
    pub fn insert_each(&mut self, what: Insert) {
        let day = |seconds| time::format(seconds, "%Y-%m-%d");
        let today = day(time::now());
        let width = self.all.len().to_string().len();
        let chance = std::hash::RandomState::new();
        let mut number = 0;
        self.each(|field| {
            number += 1;
            let date = |date: fn(&std::fs::Metadata) -> std::io::Result<std::time::SystemTime>| {
                let about = std::fs::symlink_metadata(field.path());
                let date = about.and_then(|about| date(&about));
                date.map(|date| day(time::seconds(date)))
                    .unwrap_or_default()
            };
            let text = match what {
                Insert::Number => format!("{number:0width$}"),
                Insert::Today => today.clone(),
                Insert::Created => date(std::fs::Metadata::created),
                Insert::Modified => date(std::fs::Metadata::modified),
                Insert::Folder => {
                    let folder = field.path().parent().and_then(Path::file_name);
                    folder.unwrap_or_default().to_string_lossy().into_owned()
                }
                Insert::Unique => unique(chance.hash_one(number)),
                Insert::Original => field.original().to_owned(),
            };
            let length = field.insert(&text);
            field.select_before(length);
        });
    }

    /// Writes what is selected, else the name up to its extension, in another case.
    pub fn change_case(&mut self, case: Case) {
        self.each(|field| field.change(|text| case.of(text)));
    }

    /// Replaces `find`, as it is written, in every name.
    pub fn replace(&mut self, find: &str, with: &str) {
        if !find.is_empty() {
            self.each(|field| field.replace(find, with));
        }
    }

    /// Those that change and their new names, for [`Task::Rename`](crate::Task::Rename). Spaces
    /// at either end are left out.
    pub fn plan(&self) -> Vec<(PathBuf, OsString)> {
        let named = self.all.iter().map(|field| (field.path(), field.name()));
        let changed = named.filter(|(path, name)| path.file_name() != Some(name));
        changed
            .map(|(path, name)| (path.to_path_buf(), name))
            .collect()
    }

    /// What is wrong with each name, if anything. Worked out once after each change, so it can
    /// be asked for on every frame.
    pub fn problems(&mut self, taken: &Taken<'_>) -> &[Option<Problem>] {
        let (fields, seen) = (&self.all, &mut self.seen);
        self.problems.get_or_insert_with(|| {
            let named = fields.iter().map(|field| (field.path(), field.name()));
            problems(&named.collect::<Vec<_>>(), taken, seen)
        })
    }

    /// The same as it was worked out last; empty after a change until it is asked for again.
    pub fn found_problems(&self) -> &[Option<Problem>] {
        self.problems.as_deref().unwrap_or_default()
    }

    /// Why the first name that can't be used can't be, in a sentence.
    pub fn reason(&mut self, taken: &Taken<'_>) -> Option<String> {
        let problems = self.problems(taken);
        let (at, problem) = problems
            .iter()
            .enumerate()
            .find_map(|(at, problem)| Some((at, (*problem)?)))?;
        let name = self.all.get(at)?.name();
        Some(problem.sentence(&names::shown(name)))
    }
}

fn unique(mut chance: u64) -> String {
    let mut text = String::new();
    for _ in 0..6 {
        text.extend(char::from_digit((chance % 36) as u32, 36));
        chance /= 36;
    }
    text
}
