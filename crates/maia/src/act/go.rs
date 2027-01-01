//! Commands that go somewhere.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_config::Command;
use rune::Tx;

use crate::app::App;
use crate::panel::Panel;
use crate::panels::{Edge, Id};
use crate::place;
use crate::start::{gathered, shown};
use crate::tab::{Moment, Tab};

/// What is opened at once. More is a slip of the hand.
const MOST: usize = 30;
/// How many chosen items are looked through to say whether they are bookmarks.
const MANY: usize = 1000;
/// How long a window that opens waits to hear whether its places are files. Every disk that is
/// there says so long before.
const ANSWERS: Duration = Duration::from_millis(150);

/// Whether the folder that `tab` shows can be a bookmark itself.
fn can_be_bookmarked(tab: &Tab) -> bool {
    !tab.is_gathered && tab.archive.is_none() && tab.smart.is_none() && !place::is_drawn(&tab.path)
}

impl App {
    pub(super) fn run_go(&mut self, command: Command, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        match command {
            Command::Back => self.travel(id, true, 1),
            Command::Forward => self.travel(id, false, 1),
            Command::Up => self.go_up(id),
            Command::Home => {
                let home = self.engines.around.folders.home.clone();
                self.go(id, Moment::new(home));
            }
            Command::Computer => self.go(id, Moment::new(place::COMPUTER.into())),
            Command::Timeline => self.go_timeline(),
            Command::Refresh => self.refresh(id),
            Command::AddressBar => self.go_on_from_here(id),
            Command::Activate if self.pick_enter(tx) => {}
            Command::Activate => {
                let tab = self.tab();
                let mut targets = tab.meant();
                targets.extend(tab.first());
                self.open_items(id, &targets, tx);
            }
            Command::OpenInNewTab => {
                for place in self.places_chosen(MOST) {
                    self.new_tab(id, place, false);
                }
            }
            Command::OpenInRightSplit => self.aside(id, Edge::Right),
            Command::OpenInBottomSplit => self.aside(id, Edge::Bottom),
            Command::OpenLinkTarget => self.follow_link(id),
            Command::ToggleBookmark => self.flip_bookmarks(self.to_bookmark()),
            _ => return false,
        }
        true
    }

    /// What Back, Forward or Up leads to from what the panel `id` shows. Up from the list of
    /// everything below a folder is the folder itself.
    pub fn leads(&self, id: Id, way: Command) -> Option<Moment> {
        let tab = self.tab_of(id)?;
        match way {
            Command::Back => tab.past.behind().next().cloned(),
            Command::Forward => tab.past.ahead().next().cloned(),
            _ if tab.flat => Some(Moment::new(tab.path.clone())),
            _ => Some(Moment::at(self.above(id)?, tab.path.clone())),
        }
    }

    fn above(&self, id: Id) -> Option<PathBuf> {
        let tab = self.tab_of(id)?;
        if place::is_drawn(&tab.path) {
            return None;
        }
        // What lies around the trash or a share is of no use to anyone.
        let is_root = self
            .begins_at(&tab.path)
            .is_some_and(|(root, _)| root == tab.path);
        if is_root {
            return Some(place::COMPUTER.into());
        }
        Some(
            tab.path
                .parent()
                .map_or_else(|| place::COMPUTER.into(), Path::to_path_buf),
        )
    }

    /// Goes to the folder above, with the one that was left chosen in it.
    pub fn go_up(&mut self, id: Id) {
        if let Some(to) = self.leads(id, Command::Up) {
            self.go(id, to);
        }
    }

    fn refresh(&mut self, id: Id) {
        self.refresh_git_page();
        let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
        if let Some(tab) = self.tab_of_mut(id) {
            tab.read(&rules, &shop);
        }
        self.sidebar.look(&self.engines);
        self.engines.pictures.thumbnails.try_again();
    }

    /// The folders that are chosen, `most` at most. For files it is the folder they are in, once,
    /// with them chosen in it, and the folder that is shown when nothing is chosen.
    pub fn places_chosen(&self, most: usize) -> Vec<Moment> {
        let tab = self.tab();
        let mut places: Vec<Moment> = Vec::new();
        for id in tab.meant() {
            let (Some(item), Some(path)) = (tab.item(id), tab.path_of(id)) else {
                continue;
            };
            let within = path.parent().filter(|_| !item.is_folder());
            let known = places
                .iter_mut()
                .find(|place| !place.chosen.is_empty() && within == Some(place.path.as_path()));
            if let Some(known) = known {
                known.chosen.push(path);
            } else if places.len() < most {
                places.push(match within {
                    Some(folder) => Moment::at(folder.to_path_buf(), path.clone()),
                    None => Moment::new(path),
                });
            } else {
                break;
            }
        }
        if places.is_empty() {
            places.push(Moment::new(tab.path.clone()));
        }
        places
    }

    fn aside(&mut self, id: Id, edge: Edge) {
        for to in self.places_chosen(1) {
            self.split(id, to, edge);
        }
    }

    fn follow_link(&mut self, id: Id) {
        let tab = self.tab();
        let Some(link) = tab.cursor_path().filter(|_| tab.shows_choice()) else {
            return;
        };
        self.later_there(
            id,
            move || std::fs::canonicalize(&link),
            |app, id, found| match found {
                Ok(target) => {
                    let folder = maia_base::paths::above(&target).to_path_buf();
                    app.go(id, Moment::at(folder, target));
                }
                Err(error) => app.notices.complain(maia_base::say::error(&error)),
            },
        );
    }

    /// Adds `folders` to the bookmarks, or takes them away when all of them are there.
    pub fn flip_bookmarks(&mut self, folders: Vec<PathBuf>) {
        let is_on = self.is_bookmarked(&folders);
        // They are seen to come and go in the sidebar.
        if !self.sidebar.open {
            let what = crate::files::what(&folders);
            self.notices.say(if is_on {
                format!("Removed the bookmark of {what}")
            } else {
                format!("Bookmarked {what}")
            });
        }
        let marks = &mut self.saved.bookmarks;
        for folder in folders {
            let known = marks.iter().position(|known| *known == folder);
            match known.filter(|_| is_on) {
                Some(at) => drop(marks.remove(at)),
                None if known.is_none() => marks.push(folder),
                None => {}
            }
        }
        self.keep_saved();
    }

    /// The folders that are chosen, or the one that is shown when nothing else is.
    pub(crate) fn to_bookmark(&self) -> Vec<PathBuf> {
        let tab = self.tab();
        let ids = tab.meant();
        let folders = ids
            .iter()
            .filter(|id| tab.item(**id).is_some_and(|item| item.is_folder()));
        let folders = tab.paths(folders.copied());
        if !folders.is_empty() && tab.is_real() {
            return folders;
        }
        let own = can_be_bookmarked(tab);
        own.then(|| tab.path.clone()).into_iter().collect()
    }

    /// Whether [`App::to_bookmark`] has anything, without a list of it: the menus ask this again and
    /// again, however many items are chosen.
    pub(super) fn can_bookmark(&self) -> bool {
        let tab = self.tab();
        let is_folder = |id: &u32| tab.item(*id).is_some_and(|item| item.is_folder());
        can_be_bookmarked(tab) || tab.is_real() && tab.meant().iter().any(is_folder)
    }

    /// Whether all of [`App::to_bookmark`] are bookmarks already. Never so of more than anybody
    /// has looked through.
    pub(super) fn shows_bookmarked(&self) -> bool {
        let (_, count) = self.tab().first_meant(0);
        count <= MANY && self.is_bookmarked(&self.to_bookmark())
    }

    pub(crate) fn is_bookmarked(&self, folders: &[PathBuf]) -> bool {
        let marks = &self.saved.bookmarks;
        !folders.is_empty() && folders.iter().all(|folder| marks.contains(folder))
    }

    /// Opens items: folders here, or in tabs when there are several, and files with their
    /// programs.
    pub fn open_items(&mut self, panel: Id, ids: &[u32], tx: &mut Tx) {
        let Some(tab) = self.tab_of(panel) else {
            return;
        };
        if let [one] = ids
            && tab.is_real()
            && tab.item(*one).is_some_and(|item| crate::files::runs(&item))
            && let Some(program) = tab.path_of(*one)
        {
            return self.ask_run(&program);
        }
        let (is_packed, is_trash) = (tab.archive.is_some(), tab.is_gathered);
        let opens_here = |id: &u32| {
            let item = tab.item(*id);
            item.is_some_and(|item| item.is_folder() || tab.is_archive(&item))
        };
        let few = ids.iter().copied().take(MOST);
        let (folders, files): (Vec<u32>, Vec<u32>) = few.partition(opens_here);
        let (folders, files) = (tab.paths(folders), tab.paths(files));
        if ids.len() > MOST {
            self.notices.say(format!("Opened the first {MOST}"));
        }
        self.open_folders(panel, folders, tx.mods().cmd);
        if let ([_], [id]) = (files.as_slice(), ids)
            && self.settings.picture_viewer
            && !is_packed
            && self.is_picture(panel, *id)
        {
            self.note_opened(&files);
            self.view_from(panel, Some(*id));
        } else if is_packed {
            for file in files {
                self.open_packed(file, tx);
            }
        } else if is_trash && !files.is_empty() {
            // A program would find it by another name, and keep its changes in there.
            self.properties_of(files);
        } else if !files.is_empty() {
            self.open_files(files);
        }
    }

    /// Opens `folders` in the panel `id`, or in tabs of it: `apart`, or when there are several.
    fn open_folders(&mut self, id: Id, folders: Vec<PathBuf>, apart: bool) {
        let apart = apart || self.settings.open_folders_new_tab || folders.len() > 1;
        for (at, folder) in folders.into_iter().enumerate() {
            let to = Moment::new(folder);
            if apart {
                self.new_tab(id, to, at == 0);
            } else {
                self.go(id, to);
            }
        }
    }

    fn is_picture(&self, panel: Id, id: u32) -> bool {
        let item = self.tab_of(panel).and_then(|tab| tab.item(id));
        item.is_some_and(|item| crate::inspect::is_picture(&item))
    }

    /// Notes that these files were opened, when that is wanted.
    fn note_opened(&mut self, files: &[PathBuf]) {
        if self.settings.tracks_recents() {
            for file in files {
                self.saved.note_recent(file);
            }
            self.keep_saved();
        }
    }

    /// Opens files with the programs that are for them.
    pub fn open_files(&mut self, files: Vec<PathBuf>) {
        self.note_opened(&files);
        self.launch(files);
    }

    /// Has the system open these. What starts a program that is not installed asks first.
    pub fn launch(&mut self, files: Vec<PathBuf>) {
        let launcher = Arc::clone(&self.engines.launcher);
        let is_entry = |file: &PathBuf| file.extension().is_some_and(|it| it == "desktop");
        let (entries, files) = files.into_iter().partition(is_entry);
        self.open_entries(entries);
        self.launching.push(self.engines.errand(move || {
            files
                .iter()
                .find_map(|file| launcher.open(file, None).err())
        }));
    }

    /// Opens the files that are chosen with the application `id`.
    pub fn open_by(&mut self, id: &str) {
        let tab = self.tab();
        let is_file = |id: &u32| tab.item(*id).is_some_and(|item| !item.is_folder());
        let files = tab.paths(tab.meant().into_iter().filter(is_file));
        self.open_files_by(id, files);
    }

    /// Opens `files` with the application `id`.
    pub fn open_files_by(&mut self, id: &str, files: Vec<PathBuf>) {
        let Some(program) = self.engines.catalogue.application(id) else {
            return self.notices.complain("That application is gone");
        };
        self.note_opened(&files);
        let within = self.tab().is_real().then(|| self.tab().path.clone());
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            launcher
                .launch(&program, &files, within.as_deref(), None)
                .err()
        }));
    }

    /// Shows `places` in tabs of the panel `id`, the first in the one that is there. A disk that
    /// does not answer keeps no window from opening: its place counts as a folder until it does.
    pub(crate) fn open_places(&mut self, id: Id, places: &[PathBuf]) {
        let asked: Vec<_> = places
            .iter()
            .map(|place| {
                let there = place.clone();
                (place, self.engines.errand(move || shown(&there)))
            })
            .collect();
        let end = Instant::now() + ANSWERS;
        let mut late = Vec::new();
        let mut all = Vec::new();
        for (place, answer) in asked {
            let left = end.saturating_duration_since(Instant::now());
            all.push(answer.recv_timeout(left).unwrap_or_else(|_| {
                late.push((place, answer));
                Moment::new(place.clone())
            }));
        }
        let (tabs, more) = gathered(all);
        for (at, to) in tabs.into_iter().enumerate() {
            if at == 0 {
                self.go(id, to);
            } else {
                self.new_tab(id, to, false);
            }
        }
        if let Some(more) = more {
            self.notices.say(more);
        }
        for (place, answer) in late {
            let mut tabs = self.panels.iter().flat_map(Panel::tabs);
            let Some(tab) = tabs.find(|tab| tab.path == *place) else {
                continue;
            };
            let trip = (tab.id, tab.trips);
            drop(tabs);
            self.when(answer, move |app, to, _| {
                app.in_tab(trip, |app, id| app.put_right(id, to));
            });
        }
    }

    /// Shows the file that the tab in front of the panel `id` took for a folder.
    fn put_right(&mut self, id: Id, to: Moment) {
        let view = self.view_of(&to, id);
        let Some(tab) = self.panels.get_mut(id).map(Panel::tab_mut) else {
            return;
        };
        if to.cursor.is_some() {
            // No step back leads to what never was one.
            tab.arrive(to, view, &self.rules, &self.engines.shop);
            self.rewatch();
        }
    }
}
