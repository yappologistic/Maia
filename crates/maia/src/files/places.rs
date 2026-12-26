//! Things put somewhere without a drag: into the other panel, as links, to the top of the list.

use std::collections::BTreeMap;
use std::path::PathBuf;

use maia_ops::Conflict;

use crate::app::App;

impl App {
    /// Copies or moves what is chosen into the folder of the other panel.
    pub(super) fn send_across(&mut self, moving: bool) {
        let other = self.panels.other().and_then(|id| self.tab_of(id));
        let Some(into) = other.map(|tab| tab.path.clone()) else {
            return self.notices.say("There is no other panel");
        };
        let sources = self.tab().targets();
        if sources.is_empty() {
            return self.notices.say(if moving {
                "Choose what to move first"
            } else {
                "Choose what to copy first"
            });
        }
        if crate::place::is_drawn(&into) {
            return self.notices.say("The other panel shows no folder");
        }
        self.transfer(sources, into, moving, Conflict::Ask);
    }

    /// Makes a link to each thing that is chosen, beside it.
    pub(super) fn create_links(&mut self) {
        let Some(targets) = self.chosen_on_disk("Choose what to link to first") else {
            return;
        };
        // A list of what was found has them from many folders.
        let mut folders: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for path in targets {
            if let Some(folder) = path.parent() {
                folders.entry(folder.to_path_buf()).or_default().push(path);
            }
        }
        for (into, targets) in folders {
            self.link(targets, into, false);
        }
    }

    /// Keeps what is chosen at the top of its folder, or no longer when all of it is there.
    pub(super) fn pin_to_top(&mut self) {
        let Some(paths) = self.chosen_on_disk("Choose what to pin first") else {
            return;
        };
        let pinned = &mut self.saved.pinned;
        let all = paths.iter().all(|path| pinned.contains(path));
        pinned.retain(|path| !paths.contains(path));
        let what = super::common::what(&paths);
        if !all {
            pinned.extend(paths);
        }
        self.keep_saved();
        self.rules_changed();
        self.notices.say(if all {
            format!("{what} no longer at the top")
        } else {
            format!("Pinned {what} to the top")
        });
    }
}

#[cfg(test)]
mod tests {
    use maia_config::Command;

    use crate::tests::Stage;

    #[test]
    fn things_go_to_the_other_panel_and_back_with_undo() {
        let mut stage = Stage::new(&["a.txt", "b.txt", "into/"]);
        stage.select(&["into"]);
        stage.run(Command::OpenInRightSplit);
        if stage.app().tab().path.ends_with("into") {
            let panel = stage.app().panels.other().unwrap();
            stage.app().panels.focus(panel);
        }
        for (command, stays) in [(Command::CopyToOther, true), (Command::MoveToOther, false)] {
            stage.select(&["a.txt"]);
            stage.run(command);
            assert!(stage.is("into/a.txt"));
            assert_eq!(stage.is("a.txt"), stays);
            stage.run(Command::Undo);
            assert!(stage.is("a.txt") && !stage.is("into/a.txt"));
        }
    }

    #[test]
    fn a_link_is_made_beside_what_it_leads_to() {
        let mut stage = Stage::new(&["a.txt"]);
        stage.select(&["a.txt"]);
        stage.run(Command::CreateLink);
        let to = std::fs::read_link(stage.path("a.txt (link)")).unwrap();
        assert_eq!(to, stage.path("a.txt"));
        stage.run(Command::Undo);
        assert!(!stage.is("a.txt (link)") && stage.is("a.txt"));
    }

    #[test]
    fn pinned_things_are_listed_first_until_they_are_not() {
        let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt", "folder/"]);
        stage.select(&["c.txt"]);
        stage.run(Command::PinToTop);
        assert_eq!(stage.names(), ["c.txt", "folder", "a.txt", "b.txt"]);
        let pinned = stage.path("c.txt");
        assert!(stage.app().saved.pinned.contains(&pinned));
        stage.run(Command::PinToTop);
        assert_eq!(stage.names(), ["folder", "a.txt", "b.txt", "c.txt"]);
    }
}
