//! Why a name can't be used.

use std::collections::{HashMap, HashSet};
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

/// What is wrong with each new name, if anything. A name that another one gives up is free.
pub(super) fn problems(plan: &[(&Path, OsString)], taken: &Taken<'_>) -> Vec<Option<Problem>> {
    let folder = |path: &Path| path.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut folders: HashMap<PathBuf, HashMap<&OsStr, usize>> = HashMap::new();
    for (path, name) in plan {
        let names = folders.entry(folder(path)).or_default();
        *names.entry(name).or_default() += 1;
    }
    let renamed: HashSet<&Path> = plan.iter().map(|(path, _)| *path).collect();
    let alike = |path: &Path| Some((folder(path), folded(path.file_name()?)));
    let by_alike: HashMap<_, &Path> = plan
        .iter()
        .filter_map(|(path, _)| Some((alike(path)?, *path)))
        .collect();
    let problem = |(path, name): &(&Path, OsString)| {
        if let Some(problem) = in_itself(name) {
            return Some(problem);
        }
        let names = folders.get(path.parent().unwrap_or(Path::new("")));
        let same = names.and_then(|names| names.get(name.as_os_str()));
        if same.is_some_and(|&count| count > 1) {
            return Some(Problem::Twin);
        }
        let to = path.with_file_name(name);
        // Some disks have a file also under its name in other letters.
        let given_up = || {
            let source = by_alike.get(&alike(&to)?)?;
            Some(is_one(source, &to))
        };
        let is_taken = !renamed.contains(&*to) && taken(&to) && given_up() != Some(true);
        is_taken.then_some(Problem::Taken)
    };
    plan.iter().map(problem).collect()
}

/// Whether both paths lead to the same file; a link is one itself.
fn is_one(a: &Path, b: &Path) -> bool {
    let id = |path: &Path| Place::new(path)?.look().map(|about| about.id);
    matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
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
