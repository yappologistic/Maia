//! What later launches and other programs ask of a window that is open.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use maia_base::names;
use maia_base::say;
use maia_config::Command;
use maia_desktop::join::{self, Showing};
use maia_desktop::program::is_package;
use maia_desktop::single::{Ask, Door, Listener, Request};
use rune::{AppHandle, Tx};

use super::chores;
use crate::app::App;
use crate::panel::Panel;
use crate::tab::Moment;

/// A window whose door is open to requests.
#[derive(Default)]
pub struct Requests {
    asked: Option<Receiver<Request>>,
    /// Requests whose paths are being looked at.
    looking: Vec<Receiver<Found>>,
    /// Files whose properties are shown once the list has them.
    properties: Option<Vec<PathBuf>>,
    /// What tells the system which folders this window shows, where programs look for that.
    showing: Option<Arc<Showing>>,
    /// The folders that it was told of last.
    told: Vec<PathBuf>,
    /// What the window is called.
    title: String,
    /// The window as the system knows it.
    pub window: Rc<OnceCell<AppHandle<App>>>,
}

/// What there is at the paths of a request.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// Folders to show in tabs.
    tabs: Vec<Moment>,
    /// Whether a tab that shows the folder already does.
    again: bool,
    /// Whether properties are wanted.
    properties: bool,
    /// What cannot be shown, and why.
    wrong: Vec<String>,
}

/// What a window shows for `path`: the folder there, or the one that the file is in.
pub fn shown(path: &Path) -> Moment {
    let file = path.metadata().is_ok_and(|about| !about.is_dir());
    match path.parent().filter(|_| file) {
        Some(folder) => Moment::at(folder.into(), path.into()),
        None => Moment::new(path.into()),
    }
}

/// Tabs that one launch opens. Each reads its folder, and more are nobody's intention.
const TABS: usize = 30;

/// What a window shows for all of `paths`.
fn all_shown(paths: &[PathBuf]) -> (Vec<Moment>, Option<String>) {
    gathered(paths.iter().map(|path| shown(path)))
}

/// What a window shows for what was [`shown`] of each path: a tab for each folder that was named,
/// and one for each that files were named in, with all of those chosen. Says so when some are
/// left out.
pub fn gathered(all: impl IntoIterator<Item = Moment>) -> (Vec<Moment>, Option<String>) {
    let mut tabs: Vec<Moment> = Vec::new();
    // Where the tab with the files of a folder is.
    let mut files: HashMap<PathBuf, usize> = HashMap::new();
    let mut left_out = 0;
    for moment in all {
        let is_file = !moment.chosen.is_empty();
        let known = files.get(&moment.path).filter(|_| is_file);
        if let Some(tab) = known.and_then(|at| tabs.get_mut(*at)) {
            tab.chosen.extend(moment.chosen);
        } else if tabs.len() == TABS {
            left_out += 1;
        } else {
            if is_file {
                files.insert(moment.path.clone(), tabs.len());
            }
            tabs.push(moment);
        }
    }
    let more = (left_out > 0).then(|| {
        let left_out = say::count(left_out, "path", "paths");
        format!("Opened the first {TABS} folders, without {left_out}")
    });
    (tabs, more)
}

/// Looks at what `ask` is about. A drive that does not answer keeps only this waiting.
fn look(ask: Ask) -> Found {
    let is_there = |path: &PathBuf| path.symlink_metadata().is_ok();
    let gone = |path: &PathBuf| format!("Couldn't open {}: it is not there", names::shown(path));
    match ask {
        Ask::Focus => Found::default(),
        Ask::Open(paths) => {
            let (there, gone_ones): (Vec<_>, Vec<_>) = paths.into_iter().partition(is_there);
            let (tabs, more) = all_shown(&there);
            Found {
                tabs,
                wrong: gone_ones.iter().map(gone).chain(more).collect(),
                ..Found::default()
            }
        }
        Ask::Show(paths) | Ask::Properties(paths) if paths.is_empty() => Found::default(),
        Ask::Show(ref paths) | Ask::Properties(ref paths) => {
            let mut tabs: Vec<Moment> = Vec::new();
            for path in paths.iter().filter(|path| is_there(path)) {
                // What is above everything is shown as it is.
                let folder = path.parent().unwrap_or(path);
                match tabs.iter_mut().find(|tab| tab.path == folder) {
                    Some(tab) => tab.chosen.push(path.clone()),
                    None => tabs.push(Moment::at(folder.into(), path.clone())),
                }
            }
            let nothing = tabs.is_empty().then(|| paths.first().map(gone)).flatten();
            Found {
                tabs,
                again: true,
                properties: matches!(ask, Ask::Properties(_)),
                wrong: nothing.into_iter().collect(),
            }
        }
    }
}

/// Looks at what the system says in an event that it wants opened. A program that only wants a file
/// shown asks with the same event, so a file is chosen in its folder, and so is a folder that people
/// know as one thing.
fn look_opened(paths: Vec<PathBuf>) -> Found {
    let (there, gone): (Vec<_>, Vec<_>) =
        (paths.into_iter()).partition(|path| path.symlink_metadata().is_ok());
    let (tabs, more) = gathered(there.into_iter().map(|path| match path.parent() {
        Some(folder) if is_package(&path) => Moment::at(folder.into(), path),
        _ => shown(&path),
    }));
    let gone = gone
        .iter()
        .map(|path| format!("Couldn't open {}: it is not there", names::shown(path)));
    Found {
        tabs,
        again: true,
        properties: false,
        wrong: gone.chain(more).collect(),
    }
}

impl App {
    /// Opens the door to later launches, when this window has their `listener`, and to other
    /// programs. Brings what is installed in step besides.
    pub fn stand_by(&mut self, listener: Option<Listener>) {
        let (door, asked) = Door::new(self.engines.bell.wake());
        self.requests.asked = Some(asked);
        if let Some(listener) = listener {
            listener.serve(door.clone());
        }
        let around = self.engines.around.clone();
        join::serve(&around.session, door.clone());
        let catalogue = Arc::clone(&self.engines.catalogue);
        let maia = around.program.clone();
        self.requests.showing = maia
            .and_then(|maia| chores::joined(&around, maia, Arc::clone(&catalogue)))
            .and_then(|joined| Showing::new(joined, door))
            .map(Arc::new);
        self.engines
            .long
            .run(move || chores::refresh(&around, catalogue));
    }

    /// Does what `request` asks, once it is known what is at its paths.
    pub fn take_request(&mut self, request: Request) {
        let Request { ask, token } = request;
        self.look_at(move || look(ask));
        if let Some(window) = self.requests.window.get() {
            match token {
                Some(token) => window.activate(token),
                None => window.focus(),
            }
        }
    }

    /// Shows what the system says in an event that it wants opened.
    pub fn asked_by_event(&mut self, paths: Vec<PathBuf>) {
        self.look_at(move || look_opened(paths));
        if let Some(window) = self.requests.window.get() {
            window.focus();
        }
    }

    fn look_at(&mut self, look: impl FnOnce() -> Found + Send + 'static) {
        let looking = self.engines.long_errand(look);
        self.requests.looking.push(looking);
    }

    /// Tells the system which folders this window shows, when they are others than before or
    /// `anyway`: somebody may have begun to wait for one of them, or folders open in Maia only now.
    pub(crate) fn tell_shown(&mut self, anyway: bool) {
        let Some(showing) = &self.requests.showing else {
            return;
        };
        let tabs = || {
            self.panels
                .iter()
                .map(Panel::tab)
                .filter(|tab| tab.is_real())
        };
        if !anyway && tabs().map(|tab| &tab.path).eq(&self.requests.told) {
            return;
        }
        let folders: Vec<PathBuf> = tabs().map(|tab| tab.path.clone()).collect();
        self.requests.told.clone_from(&folders);
        showing.note(folders);
        let showing = Arc::clone(showing);
        self.engines.long.run(move || showing.tell());
    }

    pub(crate) fn poll_requests(&mut self, tx: &mut Tx) -> bool {
        while let Some(request) = (self.requests.asked.as_ref()).and_then(|it| it.try_recv().ok()) {
            self.take_request(request);
        }
        let mut found = Vec::new();
        self.requests.looking.retain(|looking| {
            let answer = looking.try_recv();
            let waits = matches!(answer, Err(std::sync::mpsc::TryRecvError::Empty));
            found.extend(answer);
            waits
        });
        let changed = !found.is_empty();
        for found in found {
            self.found(found);
        }
        self.tell_shown(changed);
        self.poll_properties(tx) || changed
    }

    /// The window is called after what it shows, for the list of windows of the desktop. One that
    /// asks for a file is called what the program said.
    pub(crate) fn poll_title(&mut self, tx: &mut Tx) {
        if self.picking.is_some() {
            return;
        }
        let title = names::shown(format!("{} · Maia", self.title_of(self.tab())));
        if title != self.requests.title {
            tx.set_title(title.clone());
            self.requests.title = title;
        }
    }

    fn found(&mut self, found: Found) {
        for why in &found.wrong {
            self.notices.complain(why);
        }
        if found.properties {
            self.requests.properties = found.tabs.last().map(|tab| tab.chosen.clone());
        }
        let id = self.panels.active();
        for moment in found.tabs {
            let tabs = self.panels.now().tabs();
            let known = tabs.iter().position(|tab| {
                found.again && tab.path == moment.path && !tab.flat && !tab.hides_list()
            });
            match known {
                Some(at) => {
                    let panel = self.panels.now_mut();
                    panel.show(at);
                    panel.tab_mut().choose_when_read(&moment.chosen);
                    let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
                    self.tab_mut().read(&rules, &shop);
                }
                None => self.new_tab(id, moment, true),
            }
        }
    }

    /// The properties of files that are shown are those of what is chosen in the list.
    fn poll_properties(&mut self, tx: &mut Tx) -> bool {
        let Some(paths) = &self.requests.properties else {
            return false;
        };
        // What is asked already comes first.
        if self.tab().is_busy() || self.tab().due_in().is_some() || self.over.dialog.is_some() {
            return false;
        }
        let there = self.tab().targets() == *paths;
        self.requests.properties = None;
        if there {
            self.run(Command::Properties, tx);
        }
        there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shown_for_a_path() {
        let dir = maia_testkit::TempFolder::new();
        let (folder, file) = (dir.path().join("a"), dir.path().join("a/b.zip"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&file, "").unwrap();
        assert_eq!(shown(&folder), Moment::new(folder.clone()));
        assert_eq!(shown(&file), Moment::at(folder.clone(), file.clone()));
        assert_eq!(shown(Path::new("/nowhere")), Moment::new("/nowhere".into()));

        let found = look(Ask::Show(vec![
            file.clone(),
            folder.join("gone"),
            folder.clone(),
        ]));
        let expected = [
            Moment::at(folder.clone(), file.clone()),
            Moment::at(dir.path().into(), folder),
        ];
        assert_eq!(
            (found.tabs.as_slice(), found.wrong.len()),
            (&expected[..], 0)
        );
        let found = look(Ask::Open(vec!["/nowhere".into(), file]));
        assert_eq!((found.tabs.len(), found.wrong.len()), (1, 1));
        assert_eq!(look(Ask::Show(vec!["/nowhere/x".into()])).wrong.len(), 1);
        assert_eq!(look(Ask::Focus), Found::default());
    }

    #[test]
    fn what_an_event_names_is_opened_or_chosen() {
        let dir = maia_testkit::TempFolder::new();
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir(at("folder")).unwrap();
        for file in ["a", "b", "folder/c"] {
            std::fs::write(at(file), "").unwrap();
        }
        let named = ["a", "folder", "gone", "b", "folder/c"].map(at);
        let found = look_opened(named.to_vec());
        let mut both = Moment::at(dir.path().into(), at("a"));
        both.chosen.push(at("b"));
        let expected = [
            both,
            Moment::new(at("folder")),
            Moment::at(at("folder"), at("folder/c")),
        ];
        assert_eq!(found.tabs, expected);
        // A tab that shows the folder already is taken.
        assert!(found.again && !found.properties);
        assert_eq!(found.wrong.len(), 1);
        assert_eq!(
            look_opened(vec!["/".into()]).tabs,
            [Moment::new("/".into())]
        );
    }

    #[test]
    fn files_of_one_folder_share_a_tab_and_there_is_an_end_to_tabs() {
        let dir = maia_testkit::TempFolder::new();
        let mut paths = Vec::new();
        for folder in 0..TABS + 5 {
            let folder = dir.path().join(folder.to_string());
            std::fs::create_dir(&folder).unwrap();
            for file in ["a", "b"] {
                std::fs::write(folder.join(file), "").unwrap();
                paths.push(folder.join(file));
            }
        }
        // The folder by itself is another tab: nothing is chosen in it.
        let (few, more) = all_shown(&[paths[0].clone(), dir.path().join("0"), paths[1].clone()]);
        assert_eq!(more, None);
        assert_eq!(few.len(), 2);
        assert_eq!(few[0].chosen, paths[..2]);
        assert_eq!(few[1].chosen, Vec::<PathBuf>::new());

        let found = look(Ask::Open(paths));
        assert_eq!(found.tabs.len(), TABS);
        assert_eq!(
            found.wrong,
            ["Opened the first 30 folders, without 10 paths"]
        );
    }
}
