//! Why a name can't be used.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The longest name a file can have, in bytes.
const LONGEST: usize = 255;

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
    /// It has a "/" or a zero byte in it.
    Slash,
    /// No disk takes one as long.
    TooLong,
    /// Another one of those renamed would have it too.
    Twin,
    /// Something that is not renamed has it.
    Taken,
}

impl Problem {
    /// In a few words, beside the name.
    pub fn short(self) -> &'static str {
        match self {
            Self::Empty | Self::Folder => "no name",
            Self::Slash => "can't have /",
            Self::TooLong => "too long",
            Self::Twin => "same as another",
            Self::Taken => "already there",
        }
    }

    /// In a sentence, about the one `name` being typed.
    pub fn sentence(self, name: &str) -> String {
        match self {
            Self::Empty => "A name can't be empty".to_owned(),
            Self::Folder => format!("“{name}” is the folder itself"),
            Self::Slash => "A name can't have “/” in it".to_owned(),
            Self::TooLong => "That name is too long".to_owned(),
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
        (!renamed.contains(&*to) && taken(&to)).then_some(Problem::Taken)
    };
    plan.iter().map(problem).collect()
}

fn in_itself(name: &OsStr) -> Option<Problem> {
    let bytes = name.as_bytes();
    if bytes.trim_ascii().is_empty() {
        Some(Problem::Empty)
    } else if matches!(bytes, b"." | b"..") {
        Some(Problem::Folder)
    } else if bytes.contains(&b'/') || bytes.contains(&0) {
        Some(Problem::Slash)
    } else if bytes.len() > LONGEST {
        Some(Problem::TooLong)
    } else {
        None
    }
}
