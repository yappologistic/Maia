//! What is taken out of a repository, or told to it, from a list: links to its website, files
//! as code blocks, and lines of its `.gitignore`.

use std::path::{Path, PathBuf};

use maia_base::say;
use maia_base::work::Cancel;
use maia_config::Command;
use maia_git::share::{self, Place};
use maia_ui::{Item, icons};
use rune::Tx;

use super::Made;
use crate::app::App;
use crate::popup::Lines;

/// What is chosen, by its path and whether it is a folder.
type Chosen = Vec<(PathBuf, bool)>;

impl App {
    /// What is chosen in the list in front, else the folder itself.
    fn chosen_here(&self) -> Chosen {
        let tab = self.tab();
        let chosen = self.chosen_items();
        if chosen.is_empty() {
            return vec![(tab.path.clone(), true)];
        }
        chosen
    }

    fn chosen_items(&self) -> Chosen {
        let tab = self.tab();
        let paths = tab.targets();
        let is_folder = |path: &Path| {
            let ids = tab.listing.find([path]);
            let item = ids.first().and_then(|id| tab.item(*id));
            item.is_some_and(|item| item.is_folder() && !item.is_link())
        };
        let with = |path: PathBuf| {
            let folder = is_folder(&path);
            (path, folder)
        };
        paths.into_iter().map(with).collect()
    }

    /// Copies what is chosen as code blocks.
    pub(super) fn copy_code_blocks(&mut self) {
        let status = self.tab().status().cloned();
        let top = status.map_or_else(
            || self.tab().path.clone(),
            |status| status.root().to_owned(),
        );
        let paths: Vec<PathBuf> = self
            .chosen_here()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        let tools = self.engines.around.tools.clone();
        self.git.errand(&self.engines, move || {
            let blocks = share::code_blocks(&paths, &top, &tools, &Cancel::new());
            let note = blocks.note();
            if blocks.text.is_empty() {
                Made::Complaint(note)
            } else {
                Made::Copy(blocks.text, note)
            }
        });
    }

    /// Makes links to what is chosen, to copy them or to open them.
    pub(super) fn web_links(&mut self, opens: bool) {
        let Some(status) = self.tab().status().cloned() else {
            return self.not_in_a_repository();
        };
        let repository = status.repository().clone();
        let place = |(path, is_folder): (PathBuf, bool)| {
            Some(Place {
                path: repository.relative(&path)?.to_owned(),
                is_folder,
                line: None,
            })
        };
        let places: Vec<Place> = self.chosen_here().into_iter().filter_map(place).collect();
        let launcher = std::sync::Arc::clone(&self.engines.launcher);
        self.git.errand(&self.engines, move || {
            let links = match share::links(&repository, &places) {
                Ok(links) => links,
                Err(why) => return Made::Complaint(say::error(&why)),
            };
            if opens {
                // Each opens a page of its own, so more than a few are a mistake.
                const MOST: usize = 10;
                let mut wrong = links.text.lines().take(MOST);
                let wrong = wrong.find_map(|link| launcher.open_address(link, None).err());
                return match (wrong, links.caution) {
                    (Some(why), _) => Made::Complaint(why),
                    (None, Some(caution)) => Made::Note(capital(&caution)),
                    (None, None) => Made::Nothing,
                };
            }
            let what = match places.len() {
                1 => "Copied the link".to_owned(),
                many => format!("Copied {many} links"),
            };
            let note = match links.caution {
                Some(caution) => format!("{what}, but {caution}"),
                None => what,
            };
            Made::Copy(links.text, note)
        });
    }

    /// Adds what is chosen to the repository's `.gitignore`, or every file like it.
    pub(super) fn ignore(&mut self, alike: bool) {
        let Some(status) = self.tab().status().cloned() else {
            return self.not_in_a_repository();
        };
        let chosen = self.chosen_items();
        let repository = status.repository().clone();
        let lines: Vec<String> = if alike {
            let all = chosen
                .iter()
                .map(|(path, folder)| (path.as_path(), *folder));
            let extension = share::shared_extension(all);
            let line = extension.and_then(|extension| share::line_for_extension(&extension));
            line.into_iter().collect()
        } else {
            let line = |(path, folder): &(PathBuf, bool)| {
                share::line_for(repository.relative(path)?, *folder)
            };
            chosen.iter().filter_map(line).collect()
        };
        if lines.is_empty() {
            return self.notices.complain(if alike {
                "Select files with one extension"
            } else {
                "Select files or folders to ignore"
            });
        }
        let paths: Vec<PathBuf> = chosen.into_iter().map(|(path, _)| path).collect();
        let root = status.root().to_owned();
        self.git.errand(&self.engines, move || {
            match share::ignore(&repository, lines, &paths) {
                Ok(ignored) => Made::Changed(root, ignored.note()),
                Err(why) => Made::Complaint(say::error(&why)),
            }
        });
    }

    pub(super) fn not_in_a_repository(&mut self) {
        self.notices.complain("Not in a git repository");
    }

    /// What the menu of files has about git; nothing outside of a work tree.
    pub(crate) fn share_lines(&self, lines: &mut Lines) {
        let tab = self.tab();
        let Some(status) = tab.status() else { return };
        lines.rule();
        let chosen = self.chosen_items();
        if let [(path, false)] = chosen.as_slice()
            && status.mark(path) != Some(maia_git::status::Mark::Untracked)
        {
            let item = Item::act("File History").signed(Some(&icons::HISTORY));
            let path = path.clone();
            lines.line(item, move |app: &mut App, _: &mut Tx| {
                app.show_file_history(&path);
            });
        }
        lines.more("Git", Some(&icons::GIT_BRANCH), self.git_lines());
    }

    /// The menu behind that.
    fn git_lines(&self) -> Lines {
        let mut lines = Lines::new();
        lines
            .command(self, Command::CopyWebLink, Some(&icons::LINK))
            .command(self, Command::OpenWebLink, Some(&icons::GLOBE))
            .command(self, Command::CopyCodeBlocks, Some(&icons::CODE));
        let (ignores, alike) = self.ignore_names();
        if ignores.is_some() || alike.is_some() {
            lines.rule();
        }
        if let Some(name) = ignores {
            lines.named(self, Command::GitIgnore, Some(&icons::EYE_OFF), &name);
        }
        if let Some(name) = alike {
            lines.named(self, Command::GitIgnoreExt, None, &name);
        }
        lines
    }

    /// What ignoring the chosen items is called, and ignoring all like them. Neither is offered
    /// for what git ignores already.
    fn ignore_names(&self) -> (Option<String>, Option<String>) {
        let tab = self.tab();
        let Some(status) = tab.status() else {
            return (None, None);
        };
        let chosen = self.chosen_items();
        let is_ignored = |path: &Path| status.is_ignored(path, &tab.path);
        if chosen.is_empty() || chosen.iter().all(|(path, _)| is_ignored(path)) {
            return (None, None);
        }
        let one = match chosen.as_slice() {
            [(_, true)] => "Ignore This Folder".to_owned(),
            [_] => "Ignore This File".to_owned(),
            many => format!("Ignore These {} Items", many.len()),
        };
        let all = chosen
            .iter()
            .map(|(path, folder)| (path.as_path(), *folder));
        let alike = share::shared_extension(all);
        (
            Some(one),
            alike.map(|extension| format!("Ignore All *.{extension} Files")),
        )
    }
}

/// `words` as the beginning of a sentence.
fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
