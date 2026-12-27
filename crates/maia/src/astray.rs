//! Tabs whose folder is not there any more. They go to the nearest one that is, as a person would.

use std::path::{Path, PathBuf};

use crate::app::App;
use crate::panel::Panel;
use crate::panels::Id;
use crate::place;
use crate::tab::Moment;

impl App {
    /// Takes tabs whose folder went to where there is something, and says so for those that are
    /// looked at.
    pub fn poll_astray(&mut self) -> bool {
        let mut lost: Vec<(Id, usize, PathBuf)> = Vec::new();
        for panel in self.panels.iter_mut() {
            let id = panel.id;
            let tabs = panel.tabs_mut().iter_mut().enumerate();
            lost.extend(tabs.filter_map(|(at, tab)| Some((id, at, tab.astray()?))));
        }
        for (id, at, nearest) in &lost {
            self.go_nearest(*id, *at, nearest);
        }
        if !lost.is_empty() {
            self.rewatch();
        }
        !lost.is_empty()
    }

    /// Looks again for the folders of tabs that wait for theirs.
    pub fn look_for_lost(&mut self) {
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            if tab.waits() {
                tab.read(&self.rules, &self.engines.shop);
            }
        }
    }

    fn go_nearest(&mut self, id: Id, at: usize, nearest: &Path) {
        let to = Moment::new(nearest.to_path_buf());
        let view = self.view_of(&to, id);
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        let is_seen = panel.front() == at;
        let Some(tab) = panel.tabs_mut().get_mut(at) else {
            return;
        };
        let name = place::name(&tab.path);
        // No step back leads to what is gone. The person went nowhere, and what they asked for
        // still counts.
        let trips = tab.trips;
        tab.past.is_back_at(nearest);
        tab.arrive(to, view, &self.rules, &self.engines.shop);
        tab.trips = trips;
        if is_seen {
            self.notices
                .say(format!("“{name}” is not there. This is the nearest folder"));
        }
    }
}
