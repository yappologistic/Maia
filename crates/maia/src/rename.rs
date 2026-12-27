//! A name that is changed where it stands in the list.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use maia_base::names;
use maia_ops::Task;
use maia_ui::TextField;
use rune::{El, TextEdit, Tx};

use crate::app::App;
use crate::files::to_be_typed;
use crate::panel::Panel;
use crate::tab::Tab;

/// The key of the field.
pub const FIELD: &str = "rename";

/// A name being changed.
#[derive(Debug)]
pub struct Rename {
    /// The tab it is in.
    pub tab: u64,
    /// What is renamed.
    pub path: PathBuf,
    /// The new name so far.
    pub edit: TextEdit,
    /// Why the name cannot be taken.
    pub wrong: Option<String>,
}

const TAKEN: &str = "There is something with this name";

/// Why nothing can be called `name`, wherever it is.
pub fn wrong_name(name: &str) -> Option<String> {
    match name {
        "" => Some("A name is needed".into()),
        "." | ".." => Some("This name means a folder itself".into()),
        _ => names::unfit(name.as_ref()).map(|why| why.to_string()),
    }
}

/// Why nothing can be called `name` in the folder of `path`, which has another name now. `tab`
/// lists it, and knows the names there without asking the disk. A name that came since, or that
/// is not listed, is refused when the file gets it.
fn trouble(tab: &Tab, path: &Path, name: &str) -> Option<String> {
    wrong_name(name).or_else(|| {
        let there = path.with_file_name(name);
        let is_taken = there != path && !tab.listing.find([there.as_path()]).is_empty();
        is_taken.then(|| TAKEN.to_owned())
    })
}

impl App {
    /// Lets the name of `path` be changed in the list of the tab in front.
    pub fn rename_here(&mut self, path: PathBuf, tx: &mut Tx) {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let tab = self.tab();
        let id = tab.listing.find([path.as_path()]).first().copied();
        let is_folder = id
            .and_then(|id| tab.item(id))
            .is_some_and(|item| item.is_folder());
        let edit = to_be_typed(name, is_folder);
        self.underway.rename = Some(Rename {
            tab: self.tab().id,
            path,
            edit,
            wrong: None,
        });
        tx.focus_when_shown(FIELD, false);
    }

    /// Gives the file the name that was typed.
    pub fn rename_done(&mut self, tx: &mut Tx) {
        let Some(rename) = &mut self.underway.rename else {
            return;
        };
        let name = rename.edit.text.clone();
        let old = rename.path.file_name().unwrap_or_default();
        if name == old.to_string_lossy() {
            self.rename_never(tx);
            return;
        }
        let (path, tab) = (rename.path.clone(), rename.tab);
        let mut tabs = self.panels.iter().flat_map(Panel::tabs);
        let tab = tabs.find(|it| it.id == tab);
        rename.wrong = tab.and_then(|tab| trouble(tab, &path, &name));
        drop(tabs);
        if rename.wrong.is_none() && self.is_taken_in_archive(&path, &name) {
            let taken = || Some(TAKEN.to_owned());
            self.underway
                .rename
                .iter_mut()
                .for_each(|it| it.wrong = taken());
        }
        if let Some(why) = self
            .underway
            .rename
            .as_ref()
            .and_then(|it| it.wrong.clone())
        {
            self.notices.complain(why);
            return;
        }
        self.rename_never(tx);
        let new = path.with_file_name(&name);
        let plan = vec![(path, OsString::from(name))];
        if !self.rename_in_archive(&plan) {
            self.start(Task::Rename(plan), None);
        }
        self.tab_mut().choose_when_read(&[new]);
    }

    /// Leaves the name as it was.
    pub fn rename_never(&mut self, tx: &mut Tx) {
        self.underway.rename = None;
        tx.blur();
    }

    /// The field in place of the name of the item `id`, while that is being changed. In a tile it
    /// is `narrow`.
    pub fn rename_field(&self, tab: &Tab, id: u32, narrow: bool) -> Option<El> {
        let rename = self.underway.rename.as_ref()?;
        if rename.tab != tab.id || tab.path_of(id).as_ref() != Some(&rename.path) {
            return None;
        }
        let field = TextField::new(&self.look, FIELD, &rename.edit, "New name")
            .narrow(narrow)
            .wrong(rename.wrong.is_some())
            .el(
                |app: &mut Self| match &mut app.underway.rename {
                    Some(rename) => &mut rename.edit,
                    None => &mut app.input.nowhere,
                },
                |app: &mut Self, _| {
                    if let Some(rename) = &mut app.underway.rename {
                        rename.wrong = None;
                    }
                },
                Self::rename_done,
            );
        let field = field
            .h(26.0)
            .grow(1.0)
            .on_focus_within_change(|app: &mut Self, within, tx| {
                // Going elsewhere takes the name, as in every other file manager.
                if !within && app.underway.rename.is_some() {
                    app.rename_done(tx);
                    app.underway.rename = None;
                }
            });
        Some(match &rename.wrong {
            Some(why) => field.help(why.as_str()),
            None => field,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Stage;

    #[test]
    fn names_that_cannot_be_are_refused_with_the_reason() {
        let mut stage = Stage::new(&["here.txt", "taken.txt", ".unseen"]);
        let path = stage.path("here.txt");
        // The list knows it: the disk is not asked.
        std::fs::remove_file(stage.path("taken.txt")).unwrap();
        let tab = stage.app().tab();
        for wrong in [
            "",
            ".",
            "..",
            "a/b",
            "a\0b",
            "taken.txt",
            ".unseen",
            &"x".repeat(256),
        ] {
            assert!(trouble(tab, &path, wrong).is_some(), "{wrong:?} was taken");
        }
        for right in ["here.txt", "HERE.txt", "new.txt", " a", ".hidden", "ü"] {
            assert_eq!(trouble(tab, &path, right), None, "{right:?}");
        }
        // Not every system keeps a space at the end.
        let why = names::unfit("a ".as_ref()).map(|why| why.to_string());
        assert_eq!(trouble(tab, &path, "a "), why);
    }
}
