//! A tag on every file that has it: given another name, or taken off.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use maia_fs::gather::{Gather, Piece};
use maia_fs::smart::{Finder, SmartFolder, tag_view};
use maia_fs::tags::{Change, Edit, Outcome};
use maia_fs::walk::Options;
use maia_ops::undo::{Change as Undoable, Kind as Changed, Record};
use maia_ui::{Button, Dialog as Sheet, Kind, icons};
use rune::{Cx, El, Tx};

use super::smart::files;
use crate::app::App;
use crate::dialog::Dialog;
use crate::panel::Panel;
use crate::writes::Written;

/// Work on a tag that is under way.
pub(super) enum Work {
    /// Its files are looked for.
    Looking(Edit, Receiver<Vec<PathBuf>>),
    /// They are changed.
    Changing(Edit, Written<Outcome>),
}

/// Asks before a tag is taken off its files.
struct Remove {
    tag: String,
    paths: Vec<PathBuf>,
}

impl Dialog for Remove {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let title = format!("Remove the tag “{}”?", self.tag);
        let about = format!(
            "{} in your home folder {} it. The files stay as they are otherwise.",
            files(&self.paths),
            if self.paths.len() == 1 { "has" } else { "have" }
        );
        Sheet::new(look, "tag-remove", title)
            .icon(&icons::TAG)
            .about(about)
            .width(420.0)
            .alert()
            .foot([
                Button::new(look, "tag-remove/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "tag-remove/yes", "Remove")
                    .kind(Kind::Danger)
                    .on_press(super::rows::on(|it: &mut Self, app, _| {
                        let edit = Edit::Remove(std::mem::take(&mut it.tag));
                        app.change_tag(edit, std::mem::take(&mut it.paths));
                        crate::dialog::News::Close
                    }))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

impl App {
    /// Gives the tag `from` the name `to` on every file that has it.
    pub(super) fn name_tag(&mut self, from: String, to: String) {
        if from != to {
            self.look_for_tag(Edit::Rename(from, to));
        }
    }

    /// Asks whether `tag` is taken off every file, once it is known how many have it.
    pub(super) fn drop_tag(&mut self, tag: String) {
        self.look_for_tag(Edit::Remove(tag));
    }

    fn look_for_tag(&mut self, edit: Edit) {
        let tag = of(&edit).to_owned();
        let view = self.smart_of_tag(&tag);
        let rules = self.rules.clone();
        let options = Options {
            hidden: true,
            other_disks: rules.other_disks,
            threads: 0,
        };
        self.notices
            .say(format!("Looking for “{tag}” in your home folder…"));
        let found = self.engines.long_errand(move || {
            let root = view.root.clone();
            let finder = Finder::new(
                &view,
                rules.facts,
                rules.tags,
                rules.skip,
                maia_base::time::now(),
            );
            let (bell, heard) = std::sync::mpsc::channel();
            let wake = maia_base::Wake::new(move || {
                // Nobody listens any more once all is found.
                let _ = bell.send(());
            });
            let mut gather = Gather::below(root.clone(), options, finder, wake);
            let mut listing = maia_fs::listing::Listing::new(&root);
            loop {
                let done = gather.is_done();
                while let Some(piece) = gather.take() {
                    if let Piece::Part(batch) = piece {
                        listing.push(batch);
                    }
                }
                if done {
                    break;
                }
                // It is asked again a little later too, so that no call that came early is missed.
                let _ = heard.recv_timeout(Duration::from_millis(50));
            }
            (0..listing.end())
                .filter_map(|id| listing.path(id))
                .collect()
        });
        self.find.tag = Some(Work::Looking(edit, found));
    }

    fn change_tag(&mut self, edit: Edit, paths: Vec<PathBuf>) {
        let (tags, change) = (Arc::clone(&self.engines.tags), edit.clone());
        let doing = "Changing a tag".to_owned();
        let changed = (self.engines).write(doing, move || tags.edit(&paths, &change));
        self.find.tag = Some(Work::Changing(edit, changed));
    }

    /// Goes on with the tag that is being changed. True when there is something new to see.
    pub(crate) fn poll_tag(&mut self) -> bool {
        match self.find.tag.take() {
            None => false,
            Some(Work::Looking(edit, found)) => match found.try_recv() {
                Ok(paths) => {
                    self.tag_found(edit, paths);
                    true
                }
                Err(TryRecvError::Empty) => {
                    self.find.tag = Some(Work::Looking(edit, found));
                    false
                }
                Err(TryRecvError::Disconnected) => false,
            },
            Some(Work::Changing(edit, changed)) => match changed.try_recv() {
                Ok(outcome) => {
                    self.tag_changed(&edit, outcome);
                    true
                }
                Err(TryRecvError::Empty) => {
                    self.find.tag = Some(Work::Changing(edit, changed));
                    false
                }
                Err(TryRecvError::Disconnected) => false,
            },
        }
    }

    fn tag_found(&mut self, edit: Edit, paths: Vec<PathBuf>) {
        match edit {
            edit if paths.is_empty() => {
                let tag = of(&edit).to_owned();
                self.notices
                    .say(format!("No file in your home folder has “{tag}”"));
                self.tag_known(&edit);
            }
            Edit::Remove(tag) => self.show(Remove { tag, paths }),
            edit => self.change_tag(edit, paths),
        }
    }

    fn tag_changed(&mut self, edit: &Edit, outcome: Outcome) {
        let Outcome { changes, failed } = outcome;
        let count = changes.len();
        if count > 0 {
            let tagged = |change: Change| (change.path, change.before, change.after);
            let label = match edit {
                Edit::Rename(from, to) => format!("Renaming the tag “{from}” to “{to}”"),
                edit => format!("Removing the tag “{}”", of(edit)),
            };
            let kind = Changed::Tagged(changes.into_iter().map(tagged).collect());
            self.jobs
                .stack
                .record(Record::New(Undoable { label, kind }));
        }
        if failed.is_empty() {
            self.tag_known(edit);
        }
        let of_files = maia_base::say::count(count, "file", "files");
        if let Some((path, why)) = failed.first() {
            let name = super::name_of(path);
            self.notices
                .complain(format!("The tags of {name} can't be changed: {why}"));
        } else {
            let said = match edit {
                Edit::Rename(_, to) => format!("{of_files} now tagged “{to}”"),
                edit => format!("Removed “{}” from {of_files}", of(edit)),
            };
            self.notices.offer(said, "Undo", maia_config::Command::Undo);
        }
        self.rules_changed();
    }

    /// The sidebar follows: no file has the old name any more.
    fn tag_known(&mut self, edit: &Edit) {
        let old = of(edit);
        let place = self
            .saved
            .tags
            .iter()
            .position(|tag| tag.eq_ignore_ascii_case(old));
        if let Some(at) = place {
            self.saved.tags.remove(at);
            let known = |to: &String| {
                let mut tags = self.saved.tags.iter();
                tags.any(|tag| tag.eq_ignore_ascii_case(to))
            };
            if let Edit::Rename(_, to) = edit
                && !known(to)
            {
                self.saved.tags.insert(at, to.clone());
            }
        }
        self.keep_saved();
        // Lists of the files with the old name look for the new one.
        let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
        let new = self.smart_of_tag(match edit {
            Edit::Rename(_, to) => to,
            _ => old,
        });
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            let smart = tab.smart.as_ref();
            if smart.is_some_and(|smart| smart.tag.eq_ignore_ascii_case(old)) {
                tab.look_for(new.clone(), &rules, &shop);
            }
        }
    }

    /// The files with `tag`, whether or not it is in the sidebar.
    pub(crate) fn smart_of_tag(&self, tag: &str) -> SmartFolder {
        let mut smart = tag_view(tag);
        smart.root.clone_from(&self.engines.around.folders.home);
        smart
    }
}

fn of(edit: &Edit) -> &str {
    match edit {
        Edit::Add(tag) | Edit::Remove(tag) | Edit::Rename(tag, _) => tag,
    }
}
