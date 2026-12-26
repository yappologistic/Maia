//! What a command is done to, and why it cannot be.

use maia_base::the_bin;
use std::path::PathBuf;

use crate::app::App;
use crate::menus::Where;

impl App {
    /// What is chosen, for what is done on the disk. Says why there is nothing: `why` when
    /// nothing is chosen.
    pub(super) fn chosen_on_disk(&mut self, why: &str) -> Option<Vec<PathBuf>> {
        let trouble = match self.place() {
            Where::Archive => "Extract it from the archive first",
            Where::Trash => concat!("Restore it from ", the_bin!(), " first"),
            Where::Computer | Where::Page => why,
            Where::Folder => {
                let paths = self.tab().targets();
                if !paths.is_empty() {
                    return Some(paths);
                }
                why
            }
        };
        self.notices.say(trouble);
        None
    }

    /// The same without the folders among them.
    pub(super) fn files_on_disk(&mut self, why: &str) -> Option<Vec<PathBuf>> {
        self.chosen_on_disk(why)?;
        let tab = self.tab();
        let ids = tab.choice.targets(&tab.view).into_iter();
        let is_file = |id: &u32| tab.item(*id).is_some_and(|item| !item.is_folder());
        let files = tab.paths(ids.filter(is_file));
        if files.is_empty() {
            self.notices.say(why);
            return None;
        }
        Some(files)
    }
}
