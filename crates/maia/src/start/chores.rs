//! What is done from the terminal, without a window.

use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;

use maia_base::Wake;
use maia_base::names::shown;
use maia_base::text::{spelled, turns};
pub use maia_desktop::join::Joined;
use maia_desktop::mime::{Catalogue, Launcher};
use maia_desktop::program::Program;
use maia_desktop::update::Updater;

use super::VERSION;
use crate::engines::Surroundings;

/// Something to do to the computer. Each ends with a sentence about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chore {
    /// Copies Maia to where programs of the person are, and has the menus know it.
    Install,
    /// Takes that away.
    Uninstall,
    /// Has folders open in Maia.
    SetDefault,
    /// Has them open in what opened them before.
    UnsetDefault,
    /// Has Maia ask which file to open or save for other programs.
    SetPicker,
    /// Has the desktop ask again.
    UnsetPicker,
    /// Gets the latest version.
    Update,
}

impl Chore {
    /// Does it. Blocks until it is done.
    pub fn run(self, around: &Surroundings) -> Result<String, String> {
        let maia = program()?;
        if self == Self::Update {
            let updater = Updater::new(
                maia,
                VERSION,
                &around.folders.home,
                &maia_base::paths::cache_dir(),
                around.tools.clone(),
                Wake::none(),
            );
            return updater.update_now();
        }
        let catalogue = Catalogue::new(
            around.folders.clone(),
            around.session.clone(),
            around.tools.clone(),
        );
        let joined = joined(around, maia, Arc::new(catalogue));
        let joined = joined.ok_or("the installer of Maia does this on this system")?;
        match self {
            Self::Install => joined.install(),
            Self::Uninstall => joined.uninstall(),
            Self::SetDefault => joined.open_folders(true),
            Self::UnsetDefault => joined.open_folders(false),
            Self::SetPicker => joined.ask_for_files(true),
            Self::UnsetPicker | Self::Update => joined.ask_for_files(false),
        }
    }
}

/// This Maia on the disk.
pub(super) fn program() -> Result<Program, String> {
    Program::running().map_err(|error| maia_base::say::error(&error))
}

/// Maia's place on this desktop, where it sees to that itself.
pub fn joined(around: &Surroundings, maia: Program, catalogue: Arc<Catalogue>) -> Option<Joined> {
    let Surroundings {
        folders,
        session,
        data,
        ..
    } = around;
    Joined::new(maia, folders, session, catalogue, data)
}

/// After a start: what an earlier version put on this computer is brought in step with this one.
pub(super) fn refresh(around: &Surroundings, catalogue: Arc<Catalogue>) {
    if let Some(joined) = program()
        .ok()
        .and_then(|maia| joined(around, maia, catalogue))
    {
        joined.refresh();
    }
}

/// Says for each of `files` what opens it.
pub(super) fn which(around: &Surroundings, files: &[PathBuf]) -> String {
    let (folders, session, tools) = (
        around.folders.clone(),
        around.session.clone(),
        around.tools.clone(),
    );
    let catalogue = Catalogue::new(folders.clone(), session.clone(), tools.clone());
    let launcher = Launcher::new(Arc::new(catalogue), folders, session, tools);
    let mut words = String::new();
    for file in files {
        let opens = launcher.describe(file);
        let command: Vec<_> = opens
            .command
            .iter()
            .map(|part| part.to_string_lossy())
            .collect();
        // Writing to a string does not fail.
        let _ = writeln!(
            words,
            "{}\n  type: {} ({})\n  app:  {}\n  cmd:  {}",
            shown(file),
            opens.label,
            opens.mime,
            opens.application,
            command.join(" "),
        );
    }
    words
}

/// `words` without letters that would make a terminal do something: names of files may have any.
pub(super) fn harmless(words: &str) -> String {
    let odd = |letter: char| turns(letter) || (letter.is_control() && letter != '\n');
    spelled(words.into(), odd).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_do_nothing_to_a_terminal() {
        let words = "/a\u{1b}]0;x\u{7}\u{9b}2J\r é\n  type: Text\n";
        assert_eq!(
            harmless(words),
            "/a<U+001B>]0;x<U+0007><U+009B>2J<U+000D> é\n  type: Text\n"
        );
    }
}
