//! What is done from the terminal, without a window.

use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;

use maia_base::Wake;
pub use maia_desktop::install::Installer;
use maia_desktop::mime::{Catalogue, Launcher};
pub use maia_desktop::portal::Routing;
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
        let installer = installer(around, maia, Arc::new(catalogue));
        let picker = |on: bool| {
            let maia = installer.starts();
            let set = routing(around).set(on.then_some(maia.as_path()));
            set.map(Into::into)
                .map_err(|error| maia_base::say::error(&error))
        };
        match self {
            Self::Install => installer.install(),
            Self::Uninstall => installer.uninstall(),
            Self::SetDefault => installer.set_default(),
            Self::SetPicker => picker(true),
            Self::UnsetPicker | Self::Update => picker(false),
        }
    }
}

/// This Maia on the disk.
pub(super) fn program() -> Result<Program, String> {
    Program::running().map_err(|error| maia_base::say::error(&error))
}

/// Who asks which file to open or save.
pub fn routing(around: &Surroundings) -> Routing {
    let memory = around.data.join("previous-file-chooser.json");
    Routing::new(&around.folders, &around.session, &around.tools, memory)
}

/// What puts Maia in its place on this computer.
pub fn installer(around: &Surroundings, maia: Program, catalogue: Arc<Catalogue>) -> Installer {
    let (folders, session) = (around.folders.clone(), around.session.clone());
    Installer::new(
        maia,
        folders,
        session,
        catalogue,
        routing(around),
        &around.data,
    )
}

/// After a start: what an earlier version put on this computer is brought in step with this one.
pub(super) fn refresh(around: &Surroundings, catalogue: Arc<Catalogue>) {
    if let Ok(maia) = program() {
        installer(around, maia, catalogue).refresh();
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
            file.display(),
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
    let mut out = String::with_capacity(words.len());
    for letter in words.chars() {
        if letter.is_control() && letter != '\n' {
            out.extend(letter.escape_default());
        } else {
            out.push(letter);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_do_nothing_to_a_terminal() {
        let words = "/a\u{1b}]0;x\u{7}\u{9b}2J\r é\n  type: Text\n";
        assert_eq!(
            harmless(words),
            "/a\\u{1b}]0;x\\u{7}\\u{9b}2J\\r é\n  type: Text\n"
        );
    }
}
