//! What is in archives: opened, taken out and changed as if it lay in a folder.

#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use maia_base::say;
use maia_base::work::Cancel;
use maia_config::Command;
use maia_ops::Task;
use maia_ops::archive::{self, Change, Listing, Lock};
use rune::Tx;

use super::common::{NEW_FILE, name, what};
use super::password::After;
use crate::app::App;
use crate::ask::Name;

/// What Maia says when there is no program for archives.
const NEEDS: &str = "Archives need bsdtar, which most systems have as libarchive-tools or bsdtar";

/// Where in `archive` something called `name` can be made: under that name, or the next that is
/// free.
fn free(listing: Option<&Listing>, folder: &Path, name: &str) -> String {
    let taken = |name: &str| listing.is_some_and(|it| it.get(&folder.join(name)).is_some());
    let numbered = (1_u32..).map(|number| format!("{name} ({number})"));
    std::iter::once(name.to_owned())
        .chain(numbered)
        .find(|name| !taken(name))
        .unwrap_or_default()
}

impl App {
    /// Whether archives can be read and made here; says so when not.
    pub(super) fn has_archives(&mut self) -> bool {
        let has = archive::available(&self.engines.around.tools);
        if !has {
            self.notices.complain(NEEDS);
        }
        has
    }

    /// Does `command` when the tab in front looks into an archive and that is another thing
    /// there.
    pub fn run_in_archive(&mut self, command: Command, tx: &mut Tx) -> bool {
        let Some(archive) = self.tab().archive.clone() else {
            return false;
        };
        match command {
            Command::Cut => {
                self.notices
                    .say("Things in an archive are copied out, not cut");
            }
            Command::Duplicate | Command::CreateLink => {
                self.notices
                    .say("Copies and links are not made inside an archive");
            }
            Command::Trash | Command::DeletePermanent => {
                let targets = self.tab().targets();
                let paths = Self::inside(&archive, targets.clone());
                if !paths.is_empty() && self.can_change(&archive) {
                    self.pass_over(&targets);
                    let what = what(&paths);
                    let done = format!("Deleted {what} from {}", name(&archive));
                    self.change_archive(archive, Change::Delete(paths), Some(done));
                }
            }
            Command::NewFolder | Command::NewFile => {
                if self.can_change(&archive) {
                    self.name_in_archive(archive, command == Command::NewFolder, tx);
                }
            }
            // The usual ones find their way here once they have a name or a place.
            Command::Rename | Command::Paste => return !self.can_change(&archive),
            _ => return false,
        }
        true
    }

    /// `paths` as they are called in `archive`.
    pub(super) fn inside(archive: &Path, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let below = |path: PathBuf| path.strip_prefix(archive).ok().map(Path::to_path_buf);
        paths.into_iter().filter_map(below).collect()
    }

    fn can_change(&mut self, archive: &Path) -> bool {
        match archive::can_change(archive, &self.engines.around.tools) {
            Ok(()) => true,
            Err(why) => {
                self.notices.complain(why);
                false
            }
        }
    }

    fn change_archive(&mut self, archive: PathBuf, change: Change, done: Option<String>) {
        self.start(Task::ChangeArchive { archive, change }, done);
    }

    /// Asks for the name first: every change writes the archive anew, and giving it a name
    /// afterwards would be a second one.
    fn name_in_archive(&mut self, archive: PathBuf, folder: bool, tx: &mut Tx) {
        let here = self.tab().path.clone();
        let below = here.strip_prefix(&archive).unwrap_or(Path::new(""));
        let below = below.to_path_buf();
        let title = if folder { "New folder" } else { "New file" };
        let first = if folder { title } else { NEW_FILE };
        let listing = self.engines.archives.listed(&archive);
        let first = free(listing.as_deref(), &below, first);
        let about = format!("In {}, which is written anew.", name(&archive));
        Name::new(title, &first, "Create", move |app, typed, _| {
            let listing = app.engines.archives.listed(&archive);
            let trouble = listing.and_then(|it| archive::name_problem(&it, &below, typed.as_ref()));
            if let Some(trouble) = trouble {
                return Err(trouble);
            }
            let at = below.join(typed);
            app.tab_mut().choose_when_read(&[here.join(typed)]);
            app.change_archive(archive.clone(), Change::Make { at, folder }, None);
            Ok(())
        })
        .about(about)
        .of_file()
        .open(self, tx);
    }

    /// Whether something in the archive in front is called `name` beside `path`.
    pub fn is_taken_in_archive(&self, path: &Path, name: &str) -> bool {
        let Some(archive) = &self.tab().archive else {
            return false;
        };
        let there = path.with_file_name(name);
        let listing = self.engines.archives.listed(archive);
        listing.is_some_and(|it| {
            there
                .strip_prefix(archive)
                .is_ok_and(|there| it.get(there).is_some())
        })
    }

    /// Gives things in the archive in front other names. False when there is no archive.
    pub fn rename_in_archive(&mut self, plan: &[(PathBuf, OsString)]) -> bool {
        let Some(archive) = self.tab().archive.clone() else {
            return false;
        };
        let pairs: Vec<(PathBuf, OsString)> = plan
            .iter()
            .filter_map(|(path, name)| {
                let below = path.strip_prefix(&archive).ok()?;
                Some((below.to_path_buf(), name.clone()))
            })
            .collect();
        if !pairs.is_empty() {
            self.change_archive(archive, Change::Rename(pairs), None);
        }
        true
    }

    /// Takes everything out of the archives that are chosen, or what is chosen out of the archive
    /// that is looked into, and puts it beside the archive.
    pub(super) fn extract_here(&mut self) {
        if !self.has_archives() {
            return;
        }
        let targets = self.tab().targets();
        if let Some(archive) = self.tab().archive.clone() {
            let paths = Self::inside(&archive, targets);
            return self.extract(archive, paths);
        }
        let is_packed = |path: &PathBuf| {
            archive::is_archive(path.file_name().unwrap_or(OsStr::new("")))
                && self.kind_here(path) == Some(false)
        };
        let archives: Vec<PathBuf> = targets.into_iter().filter(is_packed).collect();
        if archives.is_empty() {
            self.notices.say("Choose an archive to extract first");
        }
        for archive in archives {
            self.extract(archive, Vec::new());
        }
    }

    fn extract(&mut self, archive: PathBuf, paths: Vec<PathBuf>) {
        let into = archive.parent().unwrap_or(Path::new("/")).to_path_buf();
        let what = match paths.as_slice() {
            [] => name(&archive),
            some => what(some),
        };
        let done = format!("Extracted {what} to {}", self.name_of_path(&into));
        self.start(
            Task::Extract {
                archive,
                paths,
                into,
            },
            Some(done),
        );
    }

    /// Opens a file that is in an archive with its program. It gets a copy: what it writes there
    /// does not come back into the archive.
    pub fn open_packed(&mut self, path: PathBuf, _: &mut Tx) {
        let archives = self.engines.archives.clone();
        let cache = self.engines.around.cache.join("maia").join("opened");
        let launcher = std::sync::Arc::clone(&self.engines.launcher);
        let asked = path.clone();
        self.later(
            move || {
                let (archive, inner) = archive::split(&path).ok_or((None, None))?;
                let copy = archives
                    .copy_to_open(&archive, &inner, &cache, &Cancel::new())
                    .map_err(|error| match Lock::of(&error) {
                        Some(lock) => (Some((archive, lock)), None),
                        None => (None, Some(say::error(&error))),
                    })?;
                launcher
                    .open(&copy, None)
                    .map_err(|error| (None, Some(error)))
            },
            move |app, opened, _| match opened {
                Ok(()) => {}
                Err((Some((archive, lock)), _)) => {
                    app.ask_password(archive, lock == Lock::WrongPassword, After::Open(asked));
                }
                Err((None, why)) => {
                    let why = why.unwrap_or_else(|| "it is not there any more".into());
                    let what = name(&asked);
                    app.notices.complain(format!("Cannot open {what}: {why}"));
                }
            },
        );
    }
}
