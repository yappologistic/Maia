//! The sidebar's own state: its places, its drives, what is typed over it.

pub mod parts;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::paths::Known;
use maia_base::words::BIN;
use maia_config::Session;
use maia_config::visits::Visit;
use maia_desktop::place::Folders;
use maia_ui::{Went, icons};
use rune::{Icon, TextEdit};

use crate::engines::Engines;
use crate::place;
use crate::places::volumes::{Volume, volumes};

/// The width it starts with, and how far it can be drawn.
const WIDTH: f32 = 220.0;
/// The same in the style of macOS, as in Finder.
const MAC_WIDTH: f32 = 168.0;
const LEAST: f32 = 168.0;
const MOST: f32 = 420.0;
/// Folders gone to lately that it shows, and those asked for, since some are gone.
pub(crate) const RECENT: usize = 10;
const ASKED: usize = 30;

/// A place everyone has.
#[derive(Clone, Debug)]
pub struct Place {
    /// What it is called.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// Its sign.
    pub icon: &'static Icon,
}

/// What is known of a bookmark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    /// A folder, or it was not looked at yet.
    #[default]
    Folder,
    /// A link to a folder.
    Link,
    /// A file.
    File,
    /// Nothing is there now. Its drive may be away.
    Gone,
}

/// What was found of bookmarks and recent folders.
struct Checked {
    marks: HashMap<PathBuf, Mark>,
    recent: Vec<PathBuf>,
}

/// A bookmark on its way to another place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moving {
    /// Where it is.
    pub from: usize,
    /// Before which one it goes.
    pub to: usize,
}

impl Moving {
    /// Whether it ends up anywhere else.
    pub fn changes(self) -> bool {
        self.to != self.from && self.to != self.from + 1
    }
}

/// What was found out away from the window.
struct Found {
    places: Vec<Place>,
    beside: Vec<Place>,
    volumes: Vec<Volume>,
}

/// The sidebar.
pub struct Sidebar {
    /// Whether it is open.
    pub open: bool,
    /// How wide it is.
    pub width: f32,
    /// How wide it is until a person draws it wider or narrower.
    usual: f32,
    /// What is typed to narrow it down; `None` when there is no field for that.
    pub filter: Option<TextEdit>,
    /// Places everyone has.
    pub places: Vec<Place>,
    /// What Finder has besides them, which only the style of macOS shows.
    pub beside: Vec<Place>,
    /// Drives, also those that could be mounted.
    pub volumes: Vec<Volume>,
    /// Whether the disk of the system has the name that it has itself.
    names_system: bool,
    /// Folders gone to lately, the last one first.
    pub recent: Vec<PathBuf>,
    /// Whether the pointer is over it: letters go to its filter then.
    pub is_pointed: bool,
    /// How far down the window its rows reach, with what is scrolled out of sight. It is known
    /// where a line shows that they go on.
    pub end: f32,
    /// Which row is the place that is shown, and which was before.
    pub went: Went,
    /// The bookmark that is being moved.
    pub moving: Option<Moving>,
    marks: HashMap<PathBuf, Mark>,
    /// The bookmarks that were looked at, and whether folders were gone to since.
    marked: Vec<PathBuf>,
    pub has_gone: bool,
    checking: Option<Receiver<Checked>>,
    /// Bookmarks may have come or gone with a drive since it began to look.
    recheck: bool,
    looking: Option<Receiver<Found>>,
    /// Something has changed since it began to look.
    again: bool,
    /// Whether there was a first look.
    known: bool,
}

impl Sidebar {
    /// As it was left.
    pub fn new(session: &Session) -> Self {
        let width = if session.sidebar_width > 0.0 {
            session.sidebar_width
        } else {
            WIDTH
        };
        Self {
            open: session.sidebar,
            width: width.clamp(LEAST, MOST),
            usual: WIDTH,
            filter: None,
            places: Vec::new(),
            beside: Vec::new(),
            volumes: Vec::new(),
            names_system: false,
            recent: Vec::new(),
            is_pointed: false,
            end: 0.0,
            went: Went::default(),
            moving: None,
            marks: HashMap::new(),
            marked: Vec::new(),
            has_gone: true,
            checking: None,
            recheck: false,
            looking: None,
            again: false,
            known: false,
        }
    }

    /// Makes it `points` wide, or as near to that as it can be.
    pub fn set_width(&mut self, points: f32) {
        self.width = points.clamp(LEAST, MOST);
        if self.usual != WIDTH && self.width == WIDTH {
            // Kept as it is, this would say that nobody chose it.
            self.width += 0.01;
        }
    }

    /// Takes the usual width of the style of macOS, or of the others, where a person never chose
    /// one.
    pub fn wear_mac(&mut self, is_mac: bool) {
        let usual = if is_mac { MAC_WIDTH } else { WIDTH };
        if self.is_usual() {
            self.width = usual;
        } else if self.width.total_cmp(&usual).is_eq() {
            // Chosen in the other style. Kept as it is, this would say that nobody chose it.
            self.width += 0.01;
        }
        self.usual = usual;
    }

    /// Whether nobody chose a width.
    fn is_usual(&self) -> bool {
        self.width.total_cmp(&self.usual).is_eq()
    }

    /// The width to keep for the next start, which is the same in every style as long as nobody
    /// chose one.
    pub fn width_to_keep(&self) -> f32 {
        if self.is_usual() { WIDTH } else { self.width }
    }

    /// Looks for places and drives again.
    pub fn look(&mut self, engines: &Engines) {
        if self.looking.is_some() {
            self.again = true;
            return;
        }
        let around = engines.around.clone();
        let (rooms, now) = (engines.rooms.clone(), engines.devices.now());
        self.looking = Some(engines.long_errand(move || Found {
            places: places(&around.folders, &around.bin.front()),
            beside: beside(&around.folders.home),
            volumes: volumes(&now, around.kernel.mounted(), &rooms),
        }));
    }

    /// Whether it is looking for places and drives now.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_looking(&self) -> bool {
        self.looking.is_some() || self.checking.is_some()
    }

    /// Whether it has looked at least once: before that there are no drives to show.
    pub fn is_known(&self) -> bool {
        self.known
    }

    /// What is typed to narrow it down, when that is something.
    pub fn sieve(&self) -> Option<&str> {
        let typed = self.filter.as_ref()?.text.trim();
        (!typed.is_empty()).then_some(typed)
    }

    /// What is known of the bookmark `path`.
    pub fn mark(&self, path: &Path) -> Mark {
        self.marks.get(path).copied().unwrap_or_default()
    }

    /// Files came or went: bookmarks may be there again, or gone.
    pub fn recheck(&mut self) {
        self.recheck = true;
    }

    /// Looks at the bookmarks and at recent folders when they are others than last time. On a
    /// thread apart from that of the drives: one on a server that has gone answers late.
    pub fn check(
        &mut self,
        engines: &Engines,
        marks: &[PathBuf],
        visits: &HashMap<PathBuf, Visit>,
    ) {
        if self.checking.is_some()
            || !(self.has_gone || self.recheck || marks != self.marked.as_slice())
        {
            return;
        }
        (self.has_gone, self.recheck) = (false, false);
        self.marked = marks.to_vec();
        let (marks, recent) = (self.marked.clone(), latest(visits));
        self.checking = Some(engines.long_errand(move || {
            Checked {
                marks: marks
                    .into_iter()
                    .map(|path| (path.clone(), mark(&path)))
                    .collect(),
                recent: recent.into_iter().filter(|path| path.is_dir()).collect(),
            }
        }));
    }

    /// Takes in what was found of them. True when it is new.
    pub fn poll_marks(&mut self) -> bool {
        let found = self.checking.as_ref().map(Receiver::try_recv);
        let Some(Ok(found)) = found else {
            if matches!(found, Some(Err(TryRecvError::Disconnected))) {
                self.checking = None;
            }
            return false;
        };
        self.checking = None;
        let is_new = self.marks != found.marks || self.recent != found.recent;
        (self.marks, self.recent) = (found.marks, found.recent);
        is_new
    }

    /// Calls the disk of the system by its own name from now on, or by what it is. True when that
    /// changes what is shown.
    pub fn name_system(&mut self, by_its_own: bool) -> bool {
        self.names_system = by_its_own;
        let mut is_new = false;
        for volume in &mut self.volumes {
            is_new |= volume.name_system(by_its_own);
        }
        is_new
    }

    /// Takes in what was found. True when there is something new.
    pub fn poll(&mut self, engines: &Engines) -> bool {
        if engines.rooms.has_news() {
            self.look(engines);
        }
        let Some(looking) = &self.looking else {
            return false;
        };
        let Ok(mut found) = looking.try_recv() else {
            return false;
        };
        self.looking = None;
        if std::mem::take(&mut self.again) {
            self.look(engines);
        }
        for volume in &mut found.volumes {
            volume.name_system(self.names_system);
        }
        let at = |places: &[Place]| -> Vec<PathBuf> {
            places.iter().map(|place| place.path.clone()).collect()
        };
        let is_new =
            !self.known || at(&self.places) != at(&found.places) || self.volumes != found.volumes;
        let is_new = is_new || at(&self.beside) != at(&found.beside);
        self.known = true;
        self.recheck |= is_new;
        self.places = found.places;
        self.beside = found.beside;
        self.volumes = found.volumes;
        is_new
    }
}

/// What is at `path`.
fn mark(path: &Path) -> Mark {
    let is_link = path.is_symlink();
    match path.metadata() {
        Ok(found) if !found.is_dir() => Mark::File,
        Ok(_) if is_link => Mark::Link,
        Ok(_) => Mark::Folder,
        Err(_) => Mark::Gone,
    }
}

/// The folders gone to last.
fn latest(visits: &HashMap<PathBuf, Visit>) -> Vec<PathBuf> {
    let mut all: Vec<_> = visits.iter().collect();
    all.sort_unstable_by(|a, b| b.1.at.cmp(&a.1.at).then_with(|| a.0.cmp(b.0)));
    let all = all.into_iter().take(ASKED);
    all.map(|(path, _)| path.clone()).collect()
}

/// What Finder has besides them. Reads the disk.
fn beside(home: &Path) -> Vec<Place> {
    let all = maia_base::paths::beside_known(home).into_iter();
    all.map(|(name, path)| Place {
        name: name.into(),
        icon: if path.starts_with(home) {
            &icons::CLOUD
        } else {
            &icons::APPLICATIONS
        },
        path,
    })
    .collect()
}

/// The places everyone has, those that are there. Reads the disk.
pub fn places(folders: &Folders, trash: &Path) -> Vec<Place> {
    let place = |name: &str, path: PathBuf, icon| Place {
        name: name.into(),
        path,
        icon,
    };
    let mut places = vec![
        place("Computer", place::COMPUTER.into(), &icons::MONITOR),
        place("Home", folders.home.clone(), &icons::HOUSE),
    ];
    for (name, known, icon) in [
        ("Desktop", Known::Desktop, &icons::DESKTOP),
        ("Downloads", Known::Downloads, &icons::DOWNLOAD),
        ("Documents", Known::Documents, &icons::FILE_TEXT),
        ("Music", Known::Music, &icons::MUSIC),
        ("Pictures", Known::Pictures, &icons::IMAGE),
        ("Videos", Known::Videos, &icons::FILM),
    ] {
        let path = known.of(&folders.home, &folders.config);
        if let Some(path) = path.filter(|path| path.is_dir()) {
            places.push(place(name, path, icon));
        }
    }
    places.push(place(BIN, trash.to_owned(), &icons::TRASH_2));
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_that_are_there_are_listed() {
        let dir = maia_testkit::TempFolder::new();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        let folders = Folders {
            config: dir.path().into(),
            home,
            ..Folders::user()
        };
        let trash = dir.path().join("trash");
        let found = places(&folders, &trash);
        let names: Vec<_> = found.iter().map(|place| place.name.as_str()).collect();
        assert_eq!(names, ["Computer", "Home", "Downloads", BIN]);
    }

    #[test]
    fn a_style_has_a_usual_width_and_a_person_has_the_last_word() {
        let mut sidebar = Sidebar::new(&Session::default());
        sidebar.wear_mac(true);
        assert_eq!((sidebar.width, sidebar.width_to_keep()), (168.0, WIDTH));
        sidebar.wear_mac(false);
        assert_eq!(sidebar.width, WIDTH);
        // What was chosen stays in every style and through the next start, also the usual width.
        sidebar.wear_mac(true);
        for wide in [300.0, WIDTH] {
            sidebar.set_width(wide);
            let session = Session {
                sidebar_width: sidebar.width_to_keep(),
                ..Session::default()
            };
            let mut next = Sidebar::new(&session);
            next.wear_mac(true);
            for sidebar in [&mut sidebar, &mut next] {
                assert!((sidebar.width - wide).abs() < 0.1);
                sidebar.wear_mac(false);
                sidebar.wear_mac(true);
                assert!((sidebar.width - wide).abs() < 0.1);
            }
        }
    }

    #[test]
    fn a_width_that_is_the_usual_one_of_the_other_style_stays_chosen() {
        let mut sidebar = Sidebar::new(&Session::default());
        sidebar.set_width(MAC_WIDTH);
        for is_mac in [true, false, true] {
            sidebar.wear_mac(is_mac);
            assert!((sidebar.width - MAC_WIDTH).abs() < 0.1);
            assert!((sidebar.width_to_keep() - MAC_WIDTH).abs() < 0.1);
        }
    }

    #[test]
    fn the_width_stays_of_use() {
        let mut sidebar = Sidebar::new(&Session::default());
        assert_eq!(sidebar.width, WIDTH);
        sidebar.set_width(5.0);
        assert_eq!(sidebar.width, LEAST);
        sidebar.set_width(5000.0);
        assert_eq!(sidebar.width, MOST);
    }
}
