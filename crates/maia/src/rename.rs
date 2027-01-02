//! A name that is changed where it stands in the list.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::names;
use maia_fs::view::View;
use maia_ops::Task;
use maia_ui::TextField;
use rune::{El, TextEdit, Tx};

use crate::app::App;
use crate::files::to_be_typed;
use crate::jobs::Began;
use crate::panel::Panel;
use crate::tab::{Glance, Tab};

/// The key of the field.
pub const FIELD: &str = "rename";

/// A name being changed.
#[derive(Debug)]
pub struct Rename {
    /// The tab it is in.
    pub tab: u64,
    /// What is renamed.
    pub path: PathBuf,
    /// The archive that is in.
    pub archive: Option<PathBuf>,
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
    /// What was just made gets its name once it is in the list.
    pub fn poll_name_next(&mut self, tx: &mut Tx) {
        let here = |path: &PathBuf| self.tab().cursor_path().as_ref() == Some(path);
        if self.underway.name_next.as_ref().is_some_and(here)
            && let Some(path) = self.underway.name_next.take()
        {
            self.underway.named_last = Some(path.clone());
            self.rename_here(path, tx);
        } else if !self.tab().awaits() {
            // Something else was chosen meanwhile, and that is no moment to ask for a name.
            self.underway.name_next = None;
        }
    }

    /// The button that made something was pressed again at once, as by a double click. That took the
    /// person out of the field that the first press had led to, which was not what they wanted.
    pub fn ask_name_again(&mut self, tx: &mut Tx) {
        let here = self.tab().cursor_path();
        if self.underway.rename.is_none() && here.is_some() && here == self.underway.named_last {
            self.underway.name_next = here;
            self.poll_name_next(tx);
        }
    }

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
            archive: self.tab().archive.clone(),
            edit,
            wrong: None,
        });
        tx.focus_when_shown(FIELD, false);
    }

    /// Gives the file the name that was typed. The person may be in another tab by now.
    pub fn rename_done(&mut self, tx: &mut Tx) {
        let Some(rename) = &self.underway.rename else {
            return;
        };
        let name = rename.edit.text.clone();
        let old = rename.path.file_name().unwrap_or_default();
        if name == old.to_string_lossy() {
            self.rename_never(tx);
            return;
        }
        let (path, number, archive) = (rename.path.clone(), rename.tab, rename.archive.clone());
        let mut tabs = self.panels.iter().flat_map(Panel::tabs);
        let tab = tabs.find(|tab| tab.id == number);
        let wrong = tab.and_then(|tab| trouble(tab, &path, &name));
        drop(tabs);
        let is_taken = |archive| self.is_taken_in_archive(archive, &path, &name);
        let is_taken = || archive.as_deref().is_some_and(is_taken);
        let wrong = wrong.or_else(|| is_taken().then(|| TAKEN.to_owned()));
        if let Some(why) = wrong {
            self.notices.complain(why.clone());
            if let Some(rename) = &mut self.underway.rename {
                rename.wrong = Some(why);
            }
            return;
        }
        self.rename_never(tx);
        let new = path.with_file_name(&name);
        let plan = vec![(path, OsString::from(name))];
        if let Some(archive) = archive {
            self.rename_in_archive(archive, &plan);
        } else {
            let began = Began::for_tab(number, self.tab_known(number).map(|tab| &*tab));
            self.start_from(began, Task::Rename(plan), None, false);
        }
        if let Some(tab) = self.tab_known(number) {
            tab.choose_when_read(&[new]);
        }
    }

    /// Whether what is renamed was drawn in the list `before` and is in another one now that its
    /// folder was read again. The field is a new one then, in another row of the pictures or of an
    /// item with another number, and the person has not gone anywhere.
    fn rename_moved(&mut self, before: &Arc<View>) -> bool {
        let Some(rename) = &self.underway.rename else {
            return false;
        };
        // Whoever goes to another tab leaves the field, whatever was read at the same time.
        let mut tabs = self.panels.iter_mut().map(Panel::tab_mut);
        let Some(tab) = tabs.find(|tab| tab.id == rename.tab) else {
            return false;
        };
        let now = tab.listing.find([rename.path.as_path()]).first().copied();
        let is_new = !Arc::ptr_eq(&tab.view, before);
        let has_moved = is_new && now.is_some_and(|now| tab.view.has(now));
        if has_moved && tab.choice.cursor == now {
            tab.glance = Some(Glance::Cursor);
        }
        has_moved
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
            .in_row(!narrow)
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
        let drawn = Arc::clone(&tab.view);
        let is_close = self.look.is_mac() && !narrow;
        let field = if is_close { field } else { field.h(26.0) };
        let field = field
            .grow(1.0)
            .on_focus_within_change(move |app: &mut Self, within, tx| {
                if !within && app.rename_moved(&drawn) {
                    tx.focus_when_shown(FIELD, false);
                    return;
                }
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
