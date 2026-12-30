//! The actions the person made: where they are offered, and running them.

use std::path::PathBuf;
use std::sync::Arc;

use maia_base::say;
use maia_config::settings::CustomAction;
use maia_desktop::action;
use maia_ui::{Item, icons};

use super::chosen::{Chosen, extension};
use crate::app::App;
use crate::ask::Ask;
use crate::popup::{self, Lines};

impl App {
    /// Adds the actions for what is chosen, or for the folder itself: in the menu when there is
    /// one, in a menu of their own when there are more.
    pub(super) fn own_actions(&self, lines: &mut Lines, folder: bool) {
        let chosen = (!folder).then(|| Chosen::of(self.tab()));
        let fits = |action: &&CustomAction| match &chosen {
            None => action.background,
            Some(chosen) => {
                chosen.is_some()
                    && chosen.all(|one| {
                        if one.is_folder() {
                            // A folder has no extension that would leave it out.
                            action.folders
                        } else {
                            action.files && action::is_for(&action.extensions, &extension(one))
                        }
                    })
            }
        };
        let is_whole = |action: &&CustomAction| {
            !action.name.trim().is_empty() && !action.command.trim().is_empty()
        };
        let own: Vec<&CustomAction> = self
            .settings
            .custom_actions
            .iter()
            .filter(is_whole)
            .filter(fits)
            .collect();
        let mut inner = Lines::new();
        for action in &own {
            let run = (*action).clone();
            let item = Item::act(action.name.trim()).signed(&icons::WRENCH);
            let known = format!("{}{}", popup::OWN, action.name);
            let into = if own.len() == 1 {
                &mut *lines
            } else {
                &mut inner
            };
            into.known(&known, item, move |app, _| app.run_own(&run, folder));
        }
        lines.more("Actions", Some(&icons::WRENCH), inner);
    }

    /// Runs an action on what is chosen, or on the folder, after asking when it wants that.
    pub fn run_own(&mut self, action: &CustomAction, folder: bool) {
        let files = if folder {
            Vec::new()
        } else {
            self.tab().targets()
        };
        let run = action.clone();
        // Taken now: the answer may come when the tab is elsewhere, and it is for this folder.
        let at = self.tab().path.clone();
        if !action.confirm {
            return self.start_own(run, at, files);
        }
        let on = if folder {
            format!("in {}", self.title_of(self.tab()))
        } else {
            format!("on {}", say::count(files.len(), "item", "items"))
        };
        let title = format!("Run “{}” {on}?", action.name);
        self.show(
            Ask::new(&icons::WRENCH, title, action.command.clone()).answer("Run", move |app, _| {
                app.start_own(run.clone(), at.clone(), files.clone());
            }),
        );
    }

    fn start_own(&mut self, own: CustomAction, folder: PathBuf, files: Vec<PathBuf>) {
        let launcher = Arc::clone(&self.engines.launcher);
        let name = own.name.clone();
        self.later(
            move || action::run(&launcher, &own.command, own.terminal, &folder, &files),
            move |app, ran, _| match ran {
                Ok(()) => app.notices.done(format!("Ran “{name}”")),
                Err(why) => app.notices.complain(format!("“{name}” failed: {why}")),
            },
        );
    }
}
