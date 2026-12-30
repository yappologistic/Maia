//! Why a name can't be used.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use maia_base::names::{Unfit, unfit};

use crate::place::{Place, folded};

/// Whether something is at a path. The listing on screen can tell for its folder without the
/// disk; for others `fs::symlink_metadata` does. The renaming itself never trusts it: it takes a
/// name only when it is free at that moment.
pub type Taken<'a> = dyn Fn(&Path) -> bool + 'a;

/// What is wrong with a new name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// There is nothing in it.
    Empty,
    /// It is "." or "..".
    Folder,
    /// No file can have it on this system.
    Unfit(Unfit),
    /// Another one of those renamed would have it too.
    Twin,
    /// Something that is not renamed has it.
    Taken,
}

impl Problem {
    /// In a few words, beside the name.
    pub fn short(self) -> String {
        let words = match self {
            Self::Empty | Self::Folder => "no name",
            Self::Unfit(Unfit::Letter(letter)) if !letter.is_control() => {
                return format!("can't have {letter}");
            }
            Self::Unfit(Unfit::Letter(_)) => "has a letter that is not seen",
            Self::Unfit(Unfit::End) => "can't end like that",
            Self::Unfit(Unfit::Device) => "kept by the system",
            Self::Unfit(Unfit::Length) => "too long",
            Self::Twin => "same as another",
            Self::Taken => "already there",
        };
        words.to_owned()
    }

    /// In a sentence, about the one `name` being typed.
    pub fn sentence(self, name: &str) -> String {
        match self {
            Self::Empty => "A name can't be empty".to_owned(),
            Self::Folder => format!("“{name}” is the folder itself"),
            Self::Unfit(why) => why.to_string(),
            Self::Twin => format!("“{name}” is there twice"),
            Self::Taken => format!("“{name}” is already here"),
        }
    }
}

/// What the disk said about files and other names for them, kept for as long as names are being
/// made: this is asked for on the thread that draws, after every key.
#[derive(Clone, Debug, Default)]
pub(super) struct Seen(HashMap<(PathBuf, OsString), bool>);

impl Seen {
    /// Whether it was seen that `name` leads to the file at `path` too.
    fn knows(&self, path: &Path, name: &OsStr) -> bool {
        self.0.get(&(path.to_path_buf(), name.to_os_string())) == Some(&true)
    }

    /// Whether `name` leads to the file at `path` too. `last` is where the last one was asked for,
    /// so that a folder is opened once for all that are in it.
    fn is_one(&mut self, path: &Path, name: &OsStr, last: &mut Option<Place>) -> bool {
        let key = (path.to_path_buf(), name.to_os_string());
        *self.0.entry(key).or_insert_with(|| {
            let (Some(folder), Some(old)) = (path.parent(), path.file_name()) else {
                return false;
            };
            let known = last.take().filter(|last| last.folder_path() == folder);
            let source = known.map_or_else(|| Place::new(path), |last| Ok(last.beside(old)));
            let Ok(source) = source else {
                return false;
            };
            let both = (source.look(), source.beside(name).look());
            let is_one = matches!(both, (Ok(a), Ok(b)) if a.id == b.id);
            *last = Some(source);
            is_one
        })
    }
}

/// What is wrong with each new name, if anything. A name that another one gives up is free.
pub(super) fn problems(
    plan: &[(&Path, OsString)],
    taken: &Taken<'_>,
    seen: &mut Seen,
) -> Vec<Option<Problem>> {
    let folder = |path: &Path| path.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut folders: HashMap<PathBuf, HashMap<&OsStr, usize>> = HashMap::new();
    for (path, name) in plan {
        let names = folders.entry(folder(path)).or_default();
        *names.entry(name).or_default() += 1;
    }
    let by_path: HashMap<&Path, usize> = plan
        .iter()
        .enumerate()
        .map(|(index, (path, _))| (*path, index))
        .collect();
    // Some disks have a file also under its name in other letters.
    let by_alike: HashMap<_, usize> = plan
        .iter()
        .enumerate()
        .filter_map(|(index, (path, _))| Some(((folder(path), folded(path.file_name()?)), index)))
        .collect();
    let mut last = None;
    let problem = |(index, (path, name)): (usize, &(&Path, OsString))| {
        if let Some(problem) = in_itself(name) {
            return Some(problem);
        }
        let names = folders.get(path.parent().unwrap_or(Path::new("")));
        let same = names.and_then(|names| names.get(name.as_os_str()));
        if same.is_some_and(|&count| count > 1) {
            return Some(Problem::Twin);
        }
        let to = path.with_file_name(name);
        let exact = by_path.get(&*to).copied();
        let holder = exact.or_else(|| by_alike.get(&(folder(path), folded(name))).copied());
        let is_taken = match holder.and_then(|at| Some((at, plan.get(at)?))) {
            // One that only gets other letters has the name still, where those are one name.
            Some((at, (old, new))) if at != index && folded(new) == folded(name) => {
                let other = if exact.is_some() { new } else { name };
                seen.is_one(old, other, &mut last) || exact.is_none() && taken(&to)
            }
            Some((_, (old, _))) => {
                let is_known = || exact.is_some() || seen.knows(old, name);
                !is_known() && taken(&to) && !seen.is_one(old, name, &mut last)
            }
            None => taken(&to),
        };
        is_taken.then_some(Problem::Taken)
    };
    plan.iter().enumerate().map(problem).collect()
}

fn in_itself(name: &OsStr) -> Option<Problem> {
    let bytes = name.as_encoded_bytes();
    if bytes.trim_ascii().is_empty() {
        Some(Problem::Empty)
    } else if matches!(bytes, b"." | b"..") {
        Some(Problem::Folder)
    } else {
        unfit(name).map(Problem::Unfit)
    }
}
