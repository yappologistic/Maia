//! Finding things: files by name, by what is in them and by what they are about, projects and
//! their tasks, copies, what takes up room, and what uses a file.
//!
//! Each module is one thing to find and owns the dialog or the page it is shown in. This one
//! knows which command opens which, and holds what several of them do with what was found.

pub mod ask;
mod builds;
mod code;
mod contents;
#[cfg(any(test, feature = "pictures"))]
pub mod demo;
mod duplicates;
mod everywhere;
mod hints;
mod holders;
mod matching;
mod projects;
mod quick;
mod rows;
#[cfg(any(test, feature = "pictures"))]
pub mod scenes;
mod smart;
mod space;
mod tags;
mod tasks;
mod tidy;
mod types;
mod versions;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::work::Cancel;
use maia_config::Command;
use maia_find::project::Git;
use maia_git::Repository;
use rune::Tx;

use crate::app::App;
use crate::tab::{Moment, Tab};

pub use contents::{Inside, found_line};
pub use everywhere::Kept;
pub use hints::{filter_buttons, filter_note, filter_spans};
pub use smart::{smart_menu, summary, tag_menu, timeline_menu};
#[cfg(test)]
pub use versions::show as show_versions;

impl App {
    pub(crate) fn run_find(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::SearchEverywhere => everywhere::open(self),
            Command::ContentSearch => self.toggle_contents(tx),
            Command::CodeSearch => code::open(self, false),
            Command::FindTodos => code::open(self, true),
            Command::QuickOpen => quick::open(self),
            Command::RecentProjects => projects::open(self),
            Command::RunTask => tasks::open(self),
            Command::SaveSmart => smart::save(self),
            Command::NewSmart => smart::new(self),
            Command::TypesFilter => types::open(self),
            Command::SelectMatching => matching::open(self),
            Command::FindDuplicates => {
                let folder = self.folder_meant();
                duplicates::open(self, folder);
            }
            Command::SpaceUsed => {
                let folder = self.folder_meant();
                space::open(self, folder);
            }
            Command::FreeUpSpace => space::open_free_up(self),
            Command::PreviousVersions => versions::open(self),
            Command::CleanBuilds => {
                let folder = self.folder_meant();
                builds::open(self, folder);
            }
            Command::CleanBuildsHome => {
                let home = self.engines.around.folders.home.clone();
                builds::open(self, home);
            }
            Command::WhatsUsing => holders::open_paths(self),
            Command::WhatsUsingPort => holders::open_ports(self),
            Command::TidyFolder => tidy::open(self),
            _ => return false,
        }
        true
    }

    /// Whether a command of these has something to do now; `None` for any other.
    pub(crate) fn can_find(&self, command: Command) -> Option<bool> {
        let tab = self.tab();
        let can = match command {
            Command::CodeSearch
            | Command::FindTodos
            | Command::RunTask
            | Command::TidyFolder
            | Command::CleanBuilds
            | Command::FindDuplicates
            | Command::SpaceUsed
            | Command::FreeUpSpace
            | Command::PreviousVersions
            | Command::WhatsUsing
            | Command::ContentSearch
            | Command::SaveSmart => self.why_not_find(command).is_none(),
            Command::TypesFilter | Command::SelectMatching => !tab.view.items.is_empty(),
            Command::SearchEverywhere
            | Command::QuickOpen
            | Command::RecentProjects
            | Command::NewSmart
            | Command::CleanBuildsHome
            | Command::WhatsUsingPort => true,
            _ => return None,
        };
        Some(can)
    }

    /// Whether what one of these turns on is on.
    pub(crate) fn on_find(&self, command: Command) -> Option<bool> {
        match command {
            Command::ContentSearch => Some(self.tab().searches_contents()),
            Command::TypesFilter => Some(!self.tab().settings.only_types.is_empty()),
            _ => None,
        }
    }

    /// Why one of these commands does nothing here.
    pub(crate) fn why_not_find(&self, command: Command) -> Option<&'static str> {
        let tab = self.tab();
        let real = tab.is_real();
        let why = match command {
            Command::CodeSearch | Command::FindTodos if !real => "Open a folder to search its code",
            Command::RunTask if !real => "Open a project to run its tasks",
            Command::TidyFolder if !real || self.is_trash(tab) => {
                "Tidy Folder works in a folder of your own"
            }
            Command::CleanBuilds | Command::FindDuplicates | Command::SpaceUsed if !real => {
                "This works in a folder on a disk"
            }
            Command::ContentSearch if !real || tab.smart.is_some() => {
                "Text in files is searched for in a folder"
            }
            Command::WhatsUsing if tab.archive.is_some() => "Nothing uses a file inside an archive",
            Command::PreviousVersions if self.file_meant().is_none() => {
                "Select one file to see its earlier versions"
            }
            Command::SaveSmart if tab.filter.text.trim().is_empty() => {
                "Type a filter first, and it can be kept as a smart folder"
            }
            Command::SaveSmart if tab.searches_contents() || tab.smart.is_some() || !real => {
                "This search can't be kept as a smart folder"
            }
            _ => return None,
        };
        Some(why)
    }

    /// The folder a command is about: the one that is chosen, when nothing else is, or the one
    /// that is shown.
    fn folder_meant(&self) -> PathBuf {
        let tab = self.tab();
        let mut chosen = tab
            .view
            .items
            .iter()
            .filter(|id| tab.choice.marks.has(**id));
        let one = chosen.next().filter(|_| chosen.next().is_none());
        one.filter(|id| tab.item(**id).is_some_and(|item| item.is_folder()))
            .and_then(|id| tab.path_of(*id))
            .unwrap_or_else(|| tab.path.clone())
    }

    /// The one file a command is about.
    fn file_meant(&self) -> Option<PathBuf> {
        let tab = self.tab();
        if !tab.is_real() || self.is_trash(tab) {
            return None;
        }
        let targets = tab.choice.targets(&tab.view);
        let [id] = targets.as_slice() else {
            return None;
        };
        let item = tab.item(*id)?;
        (!item.is_folder()).then(|| tab.path_of(*id)).flatten()
    }

    pub(crate) fn is_trash(&self, tab: &Tab) -> bool {
        maia_ops::destination::is_trash(&tab.path, &self.engines.around.trash)
    }

    /// Git for the engines that ask it about projects; `None` where there is none.
    fn git(&self) -> Option<Git> {
        let tools = self.engines.around.tools.clone();
        if !tools.have("git") {
            return None;
        }
        Some(Arc::new(
            move |root: &Path, question: &[&str], cancel: &Cancel| {
                let repository = Repository::around(root, &tools);
                repository
                    .ok_or(io::ErrorKind::NotFound)?
                    .until(cancel)
                    .ask(question)
            },
        ))
    }

    /// Shows `path` in its folder, or the folder that it is: here, or in a tab of its own.
    fn show_found(&mut self, path: PathBuf, folder: bool, apart: bool) {
        let id = self.panels.active();
        let to = match path.parent().filter(|_| !folder) {
            Some(above) => Moment::at(above.to_path_buf(), path),
            None => Moment::new(path),
        };
        if apart {
            self.new_tab(id, to, true);
        } else {
            self.go(id, to);
        }
    }

    /// A folder in a title or a sentence: `home` for the home folder, else its path.
    fn place_words(&self, path: &Path, home: &str) -> String {
        if path == self.engines.around.folders.home {
            home.to_owned()
        } else {
            self.short(path)
        }
    }

    /// The name of a folder, the home folder's being "Home".
    fn name_of_place(&self, path: &Path) -> String {
        if path == self.engines.around.folders.home {
            "Home".into()
        } else {
            self.name_of_path(path)
        }
    }
}

/// `path` with `~` for `home`.
fn short(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// A name to show, whatever its bytes are.
fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}
