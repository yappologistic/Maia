//! What the system calls the kinds of files, for the style of macOS: there a list says what Finder
//! says. It is asked on a thread of its own and once for each ending; until it has answered, the
//! words are Maia's.

use std::path::Path;

use maia_base::Wake;
use maia_base::names::extension_at;
use maia_desktop::mime::{Shape, Types, words_of_system};
use maia_fs::learn::Learned;

/// What Finder calls a program without an ending.
const PROGRAM: &str = "Unix Executable File";
/// The ending of an application, which is a folder.
const APPLICATION: &str = "app";

/// The words of the system, by endings in small letters. Those of a file that it knows nothing of
/// are at no ending at all.
#[derive(Debug)]
pub struct Kinds(Learned<String>);

impl Kinds {
    /// Calls `wake` when the system has answered.
    pub fn new(wake: Wake) -> Self {
        Self(Learned::new(
            "kinds",
            |ending| words_of_system(ending.to_str()?),
            wake,
        ))
    }

    /// What a file called `name` is called in Finder. Where that has only its word for any file and Maia's
    /// `types` have a better one, that one is left to be shown, as it is until the system has
    /// answered: both are `None`.
    pub fn of(&self, types: &Types, name: &str, shape: Shape) -> Option<String> {
        let (is_folder, at) = (shape == Shape::Folder, extension_at(name.as_bytes()));
        let ending = name.get(at..).unwrap_or_default().to_lowercase();
        if is_folder && ending != APPLICATION {
            return None;
        }
        if !ending.is_empty()
            && let Some(words) = self.0.ask(Path::new(&ending))?
        {
            return Some(words.to_string());
        }
        if is_folder || types.has_words(name) {
            None
        } else if shape == Shape::Executable {
            Some(PROGRAM.to_owned())
        } else {
            let any = self.0.ask(Path::new(""))?;
            any.map(|words| words.to_string())
        }
    }

    /// Changes whenever the system has answered.
    pub fn generation(&self) -> u64 {
        self.0.generation()
    }

    /// Has the system call files with this `ending` so.
    #[cfg(test)]
    pub fn learn(&self, ending: &str, words: &str) {
        self.0.learn(Path::new(ending), Some(words.to_owned()));
    }
}
