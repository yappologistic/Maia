//! A Maia in small, with files that somebody made up: what the films play in, and what a person
//! can try the keys in.
//!
//! It knows nothing of the window around it or of a disk. What a command does here is done to the
//! table of names below, and is gone with it.

use std::collections::BTreeMap;

use maia_config::Command;

use crate::palette::Typed;

/// How many things found are shown at once.
pub const FOUND: usize = 5;
/// How many changes can be taken back.
const CHANGES: usize = 20;

/// Something in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub is_folder: bool,
    /// How large it is, or what is said of it in its place.
    pub note: &'static str,
    pub state: State,
}

/// What Git says of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Same,
    New,
    Changed,
}

impl Item {
    fn of(line: &str, note: &'static str) -> Self {
        let name = line.trim_end_matches('/');
        Self {
            name: name.to_owned(),
            is_folder: name != line,
            note,
            state: match note {
                "New" => State::New,
                "Changed" | "2 changed" => State::Changed,
                _ => State::Same,
            },
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.name.starts_with('.')
    }
}

/// A folder: its name, which no other one has, the one it is in, and what is in it.
type Folder = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const TREE: &[Folder] = &[
    (
        "Home",
        "",
        &[
            (".config/", ""),
            ("Documents/", ""),
            ("Music/", ""),
            ("Pictures/", ""),
            ("Projects/", ""),
            (".profile", "1 KB"),
            ("harbor.jpg", "3.8 MB"),
            ("shopping.md", "1.2 KB"),
        ],
    ),
    (".config", "Home", &[("mail.toml", "2 KB")]),
    (
        "Documents",
        "Home",
        &[
            ("House/", ""),
            ("Norway/", ""),
            ("letter.md", "4 KB"),
            ("rent.csv", "840 B"),
        ],
    ),
    (
        "House",
        "Documents",
        &[("floor.png", "210 KB"), ("paint.csv", "620 B")],
    ),
    (
        "Norway",
        "Documents",
        &[
            ("Day one/", ""),
            ("costs.csv", "840 B"),
            ("ferry.jpg", "2.7 MB"),
            ("route.md", "3 KB"),
        ],
    ),
    (
        "Day one",
        "Norway",
        &[("fjord.jpg", "4.4 MB"), ("tent.jpg", "3.1 MB")],
    ),
    (
        "Music",
        "Home",
        &[
            ("morning.flac", "28 MB"),
            ("rain.flac", "31 MB"),
            ("waltz.flac", "24 MB"),
        ],
    ),
    (
        "Pictures",
        "Home",
        &[
            ("Camera/", ""),
            ("Holiday photos/", ""),
            ("Wallpapers/", ""),
            (".album", "12 KB"),
            ("birthday.jpg", "3.4 MB"),
            ("garden.jpg", "4.7 MB"),
            ("lake.jpg", "5.2 MB"),
            ("map.png", "1.9 MB"),
            ("scan.png", "640 KB"),
        ],
    ),
    (
        "Camera",
        "Pictures",
        &[
            ("beach.jpg", "4.1 MB"),
            ("harbor.jpg", "3.8 MB"),
            ("market.jpg", "3.3 MB"),
            ("sunset.jpg", "2.9 MB"),
        ],
    ),
    (
        "Holiday photos",
        "Pictures",
        &[
            ("boat.jpg", "3.6 MB"),
            ("cabin.jpg", "4.0 MB"),
            ("dunes.jpg", "2.8 MB"),
        ],
    ),
    (
        "Wallpapers",
        "Pictures",
        &[("dawn.png", "2.2 MB"), ("moss.png", "2.6 MB")],
    ),
    ("Projects", "Home", &[("lamp/", "2 changed")]),
    (
        "lamp",
        "Projects",
        &[
            ("docs/", ""),
            ("src/", "2 changed"),
            ("lamp.rs", "New"),
            ("main.rs", "Changed"),
            ("readme.md", "2 KB"),
        ],
    ),
    ("docs", "lamp", &[("wiring.md", "5 KB")]),
    (
        "src",
        "lamp",
        &[("glow.rs", "Changed"), ("switch.rs", "Changed")],
    ),
];

/// The folder `name` is in; none for the one that holds all others.
fn above(name: &str) -> Option<&'static str> {
    let found = TREE.iter().find(|(folder, _, _)| *folder == name);
    found
        .map(|(_, above, _)| *above)
        .filter(|above| !above.is_empty())
}

/// The name of a folder as the table has it.
fn known(name: &str) -> Option<&'static str> {
    let mut all = TREE.iter().map(|(folder, _, _)| *folder);
    all.find(|folder| *folder == name)
}

/// The folders from the home folder down to where `name` is in, as they are read.
pub fn way_to(name: &str) -> Vec<&'static str> {
    let mut way: Vec<_> = std::iter::successors(above(name), |folder| above(folder)).collect();
    way.reverse();
    if let Some(home) = way.first_mut() {
        *home = "~";
    }
    way
}

/// The commands that do something here, for the palette.
const COMMANDS: &[Command] = &[
    Command::Duplicate,
    Command::CompressZip,
    Command::ToggleHidden,
    Command::Trash,
    Command::SplitRight,
    Command::CopyToOther,
    Command::ToggleInspector,
    Command::Undo,
];
/// Those of the menu of a file, as it has them.
const MENU: &[Command] = &[
    Command::Activate,
    Command::Copy,
    Command::Duplicate,
    Command::CompressZip,
    Command::ToggleInspector,
    Command::Trash,
];

/// A list of files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub at: &'static str,
    /// The other folders that are open here, in tabs before this one.
    pub tabs: Vec<&'static str>,
    pub cursor: usize,
    been: Vec<&'static str>,
}

impl Panel {
    fn new(at: &'static str) -> Self {
        Self {
            at,
            tabs: Vec::new(),
            cursor: 0,
            been: Vec::new(),
        }
    }
}

/// What is open over the files, with what was typed in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Over {
    pub what: Sheet,
    pub typed: String,
    pub at: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    GoTo,
    Palette,
    Menu,
}

/// Something that was found by typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Folder(&'static str),
    Command(Command),
}

impl Found {
    pub fn name(self) -> &'static str {
        match self {
            Self::Folder(name) => name,
            Self::Command(command) => command.info().title,
        }
    }
}

/// What a person, or a film, has done with it, for whoever counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// Went to a folder that was found by typing.
    Went,
    /// Ran a command that was found by its name.
    Ran,
    /// Copied something into the other panel.
    Copied,
    /// Has a file open beside the list.
    Looked,
}

/// The small window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Little {
    folders: BTreeMap<&'static str, Vec<Item>>,
    pub panels: Vec<Panel>,
    pub active: usize,
    pub over: Option<Over>,
    /// Whether what is in a file is shown beside the list.
    pub inside: bool,
    /// Whether hidden files are listed.
    pub hidden: bool,
    /// What it says at its foot, and whether that can be taken back.
    pub says: Option<(String, bool)>,
    before: Vec<BTreeMap<&'static str, Vec<Item>>>,
    copied: Option<Item>,
}

impl Little {
    /// One that shows the folder `at`.
    pub fn new(at: &'static str) -> Self {
        let folders = TREE.iter().map(|(name, _, items)| {
            let items = items.iter().map(|(name, note)| Item::of(name, note));
            (*name, items.collect())
        });
        Self {
            folders: folders.collect(),
            panels: vec![Panel::new(at)],
            active: 0,
            over: None,
            inside: false,
            hidden: false,
            says: None,
            before: Vec::new(),
            copied: None,
        }
    }

    /// The same with this item chosen.
    #[must_use]
    pub fn on(mut self, name: &str) -> Self {
        self.choose(name);
        self
    }

    /// What the panel lists.
    pub fn items(&self, panel: &Panel) -> Vec<&Item> {
        let all = self.folders.get(panel.at).into_iter().flatten();
        all.filter(|item| self.hidden || !item.is_hidden())
            .collect()
    }

    /// How many things are in a folder.
    pub fn count(&self, folder: &str) -> usize {
        self.folders.get(folder).map_or(0, |items| {
            let seen = |item: &&Item| self.hidden || !item.is_hidden();
            items.iter().filter(seen).count()
        })
    }

    pub fn panel(&self) -> Option<&Panel> {
        self.panels.get(self.active)
    }

    /// What is chosen in the panel that has the keyboard.
    pub fn chosen(&self) -> Option<&Item> {
        let panel = self.panel()?;
        self.items(panel).get(panel.cursor).copied()
    }

    fn choose(&mut self, name: &str) {
        let Some(panel) = self.panel() else { return };
        let at = self.items(panel).iter().position(|item| item.name == name);
        if let (Some(at), Some(panel)) = (at, self.panels.get_mut(self.active)) {
            panel.cursor = at;
        }
    }

    /// Chooses the item `at` of a panel.
    pub fn point(&mut self, panel: usize, at: usize) {
        if panel < self.panels.len() {
            self.active = panel;
        }
        let count = self.panel().map_or(0, |panel| self.items(panel).len());
        if let Some(panel) = self.panels.get_mut(self.active) {
            panel.cursor = at.min(count.saturating_sub(1));
        }
        self.says = None;
    }

    /// Goes by `steps` in what is open over the files, or in the list.
    pub fn step(&mut self, steps: isize) {
        let found = self.found().len();
        if let Some(over) = &mut self.over {
            over.at = moved(over.at, steps, found);
            return;
        }
        if let Some(panel) = self.panel() {
            let (active, at) = (self.active, panel.cursor);
            let at = moved(at, steps, self.items(panel).len());
            self.point(active, at);
        }
    }

    /// Goes to the folder called `name`.
    pub fn go(&mut self, name: &str) {
        let Some(to) = known(name) else { return };
        let Some(panel) = self.panels.get_mut(self.active) else {
            return;
        };
        if panel.at != to {
            panel.been.push(panel.at);
            (panel.at, panel.cursor) = (to, 0);
        }
        self.says = None;
    }

    /// Letters that were typed: into what is open, or for the first name that begins with them.
    pub fn write(&mut self, text: &str) {
        if let Some(over) = &mut self.over {
            if over.typed.chars().count() < 40 {
                over.typed.push_str(text);
            }
            over.at = 0;
            return;
        }
        let Some(panel) = self.panel() else { return };
        let begins = |item: &&Item| item.name.to_lowercase().starts_with(&text.to_lowercase());
        let name = self.items(panel).into_iter().find(begins);
        if let Some(name) = name.map(|item| item.name.clone()) {
            self.choose(&name);
        }
    }

    /// Takes a letter back.
    pub fn rub(&mut self) {
        if let Some(over) = &mut self.over {
            over.typed.pop();
            over.at = 0;
        }
    }

    /// What fits what was typed, the best first.
    pub fn found(&self) -> Vec<Found> {
        let Some(over) = &self.over else {
            return Vec::new();
        };
        let all: Vec<Found> = match over.what {
            Sheet::GoTo => {
                let folders = TREE.iter().filter(|(name, _, _)| !name.starts_with('.'));
                folders.map(|(name, _, _)| Found::Folder(name)).collect()
            }
            Sheet::Palette => COMMANDS.iter().map(|it| Found::Command(*it)).collect(),
            Sheet::Menu => MENU.iter().map(|it| Found::Command(*it)).collect(),
        };
        let typed = Typed::new(&over.typed);
        let ranked = all
            .into_iter()
            .filter_map(|found| Some((typed.rank(found.name())?, found)));
        let mut ranked: Vec<_> = ranked.collect();
        ranked.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        let most = if over.what == Sheet::Menu {
            MENU.len()
        } else {
            FOUND
        };
        ranked.truncate(most);
        ranked.into_iter().map(|(_, found)| found).collect()
    }

    /// Takes what was found at this place.
    pub fn take(&mut self, at: usize) -> Option<Done> {
        let found = self.found().get(at).copied()?;
        self.over = None;
        match found {
            Found::Folder(name) => {
                self.go(name);
                Some(Done::Went)
            }
            Found::Command(command) => {
                let done = self.run(command);
                Some(done.unwrap_or(Done::Ran))
            }
        }
    }

    /// Closes what is open over the files. False when nothing is.
    pub fn close(&mut self) -> bool {
        self.over.take().is_some()
    }

    fn open(&mut self, what: Sheet) {
        self.says = None;
        self.over = Some(Over {
            what,
            typed: String::new(),
            at: 0,
        });
    }

    fn say(&mut self, words: String, can_undo: bool) {
        self.says = Some((words, can_undo));
    }

    /// Does what a command does, as far as that can be tried here, and says so where it cannot.
    pub fn run(&mut self, command: Command) -> Option<Done> {
        self.says = None;
        match command {
            Command::GoTo | Command::QuickOpen | Command::AddressBar => self.open(Sheet::GoTo),
            Command::Palette => self.open(Sheet::Palette),
            Command::ContextMenu => self.open(Sheet::Menu),
            Command::Activate => return self.enter(),
            Command::Up => {
                let up = self.panel().and_then(|panel| above(panel.at));
                let was = self.panel().map(|panel| panel.at);
                if let Some(up) = up {
                    self.go(up);
                    self.choose(was.unwrap_or_default());
                }
            }
            Command::Back => {
                if let Some(panel) = self.panels.get_mut(self.active)
                    && let Some(at) = panel.been.pop()
                {
                    (panel.at, panel.cursor) = (at, 0);
                }
            }
            Command::Home => self.go("Home"),
            Command::SplitRight | Command::SplitBottom => self.split(),
            Command::ClosePanel if self.panels.len() > 1 => {
                self.panels.remove(self.active);
                self.active = 0;
            }
            Command::FocusNextPanel | Command::FocusPrevPanel => {
                self.active = (self.active + 1) % self.panels.len().max(1);
            }
            Command::NewTab | Command::DuplicateTab => {
                if let Some(panel) = self.panels.get_mut(self.active) {
                    panel.tabs.push(panel.at);
                }
            }
            Command::ToggleHidden => {
                self.show_hidden(!self.hidden);
            }
            Command::ToggleInspector | Command::QuickLook => self.inside = !self.inside,
            Command::Copy => {
                self.copied = self.chosen().cloned();
                if let Some(item) = &self.copied {
                    let words = format!("Copied {}", item.name);
                    self.say(words, false);
                }
            }
            Command::Paste => return self.paste(),
            Command::CopyToOther => return self.copy_across(),
            Command::Duplicate => self.duplicate(),
            Command::CompressZip => self.compress(),
            Command::Trash => {
                if let Some(name) = self.chosen().map(|item| item.name.clone()) {
                    self.change(|items| items.retain(|item| item.name != name));
                    self.step(0);
                    let bin = maia_base::words::BIN;
                    self.say(format!("Moved {name} to the {bin}"), true);
                }
            }
            Command::Undo => match self.before.pop() {
                Some(before) => {
                    self.keep(|it| it.folders = before);
                    self.step(0);
                    self.say("Undone. All is as it was".into(), false);
                }
                None => self.say("Nothing to undo".into(), false),
            },
            other => {
                let title = other.info().title.trim_end_matches('…');
                self.say(format!("“{title}” works in the real window"), false);
            }
        }
        self.looks()
    }

    /// Whether a file can be seen into now.
    pub fn looks(&self) -> Option<Done> {
        let is_file = self.chosen().is_some_and(|item| !item.is_folder);
        (self.inside && is_file).then_some(Done::Looked)
    }

    /// Opens what is chosen.
    fn enter(&mut self) -> Option<Done> {
        let item = self.chosen()?.clone();
        if item.is_folder && known(&item.name).is_none() {
            // One that was made here is only a name.
            self.say(format!("{} is empty here", item.name), false);
        } else if item.is_folder {
            self.go(&item.name);
        } else {
            let words = format!("{} opens in the program it belongs to", item.name);
            self.say(words, false);
        }
        self.looks()
    }

    /// A second panel beside the first, which has the keyboard then, as in the real window. It
    /// shows another folder here, so that there is something to copy.
    fn split(&mut self) {
        if self.panels.len() > 1 {
            return self.say("There are two panels already".into(), false);
        }
        let at = self.panel().map_or("Home", |panel| panel.at);
        let other = if at == "Norway" { "Camera" } else { "Norway" };
        self.panels.push(Panel::new(other));
        self.active = 1;
        let first = self.panel().map(|panel| self.items(panel));
        let first = first.into_iter().flatten().find(|item| !item.is_folder);
        if let Some(name) = first.map(|item| item.name.clone()) {
            self.choose(&name);
        }
    }

    /// Changes what is in the folder in front, so that it can be taken back.
    fn change(&mut self, with: impl FnOnce(&mut Vec<Item>)) {
        if let Some(at) = self.panel().map(|panel| panel.at) {
            self.change_in(at, with);
        }
    }

    fn change_in(&mut self, folder: &'static str, with: impl FnOnce(&mut Vec<Item>)) {
        if self.before.len() >= CHANGES {
            self.before.remove(0);
        }
        self.before.push(self.folders.clone());
        self.keep(|it| {
            let items = it.folders.entry(folder).or_default();
            with(items);
            let place = |item: &Item| item.name.trim_start_matches('.').to_owned();
            items.sort_by_key(|item| (!item.is_folder, place(item)));
        });
    }

    /// Lists hidden files, or no longer.
    pub fn show_hidden(&mut self, on: bool) {
        self.keep(|it| it.hidden = on);
    }

    /// Does `change`, after which each panel is at the item it was at, wherever that is now.
    fn keep(&mut self, change: impl FnOnce(&mut Self)) {
        let name = |panel: &Panel| Some(self.items(panel).get(panel.cursor)?.name.clone());
        let names: Vec<_> = self.panels.iter().map(name).collect();
        change(self);
        let places = self.panels.iter().zip(names).map(|(panel, name)| {
            let mut items = self.items(panel).into_iter();
            items.position(|item| Some(&item.name) == name.as_ref())
        });
        let places: Vec<_> = places.collect();
        for (panel, place) in self.panels.iter_mut().zip(places) {
            panel.cursor = place.unwrap_or(panel.cursor);
        }
    }

    fn copy_across(&mut self) -> Option<Done> {
        let other = self.panels.get(1 - self.active.min(1)).map(|it| it.at);
        let Some(to) = other.filter(|_| self.panels.len() > 1) else {
            self.say("There is no other panel".into(), false);
            return None;
        };
        let item = self.chosen()?.clone();
        self.put(item, to)
    }

    fn paste(&mut self) -> Option<Done> {
        let Some(item) = self.copied.clone() else {
            self.say("There is nothing to paste".into(), false);
            return None;
        };
        let to = self.panel()?.at;
        let name = item.name.clone();
        let done = self.put(item, to);
        self.choose(&name);
        done.filter(|_| self.panels.len() > 1)
    }

    fn put(&mut self, item: Item, to: &'static str) -> Option<Done> {
        let name = item.name.clone();
        let there = self.folders.get(to).into_iter().flatten();
        if there.into_iter().any(|other| other.name == name) {
            self.say(format!("{name} is there already"), false);
            return None;
        }
        self.change_in(to, |items| items.push(item));
        self.say(format!("Copied {name} to {to}"), true);
        Some(Done::Copied)
    }

    fn duplicate(&mut self) {
        let Some(item) = self.chosen().cloned() else {
            return;
        };
        let (stem, end) = match item.name.rsplit_once('.') {
            Some((stem, end)) if !item.is_folder => (stem, format!(".{end}")),
            _ => (item.name.as_str(), String::new()),
        };
        self.add(&format!("{stem} copy{end}"), &item, "Duplicated");
    }

    fn compress(&mut self) {
        let Some(item) = self.chosen().cloned() else {
            return;
        };
        let name = format!("{}.zip", item.name);
        let file = Item {
            is_folder: false,
            note: if item.is_folder { "12 MB" } else { item.note },
            state: State::Same,
            ..item
        };
        self.add(&name, &file, "Compressed");
    }

    /// Puts something called `name` beside what is chosen and chooses that.
    fn add(&mut self, name: &str, like: &Item, did: &str) {
        let is_there = |items: &[&Item]| items.iter().any(|item| item.name == name);
        if self
            .panel()
            .is_some_and(|panel| is_there(&self.items(panel)))
        {
            return self.say(format!("{name} is there already"), false);
        }
        let from = self.chosen().map(|item| item.name.clone());
        let item = Item {
            name: name.to_owned(),
            ..like.clone()
        };
        self.change(|items| items.push(item));
        self.choose(name);
        self.say(format!("{did} {}", from.unwrap_or_default()), true);
    }
}

fn moved(at: usize, steps: isize, count: usize) -> usize {
    at.saturating_add_signed(steps).min(count.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(it: &Little) -> &str {
        it.chosen().map_or("", |item| item.name.as_str())
    }

    #[test]
    fn what_is_chosen_stays_so_when_others_come_and_go_before_it() {
        let mut it = Little::new("Pictures").on("lake.jpg");
        it.run(Command::ToggleHidden);
        assert_eq!(chosen(&it), "lake.jpg");
        // Also in the panel that something is copied into.
        it.run(Command::SplitRight);
        assert_eq!(it.run(Command::CopyToOther), Some(Done::Copied));
        it.active = 0;
        assert_eq!(chosen(&it), "lake.jpg");
        it.run(Command::Undo);
        assert_eq!(chosen(&it), "lake.jpg");
    }

    #[test]
    fn each_folder_is_in_one_that_is_there_and_all_that_changed_comes_back() {
        for (name, above, items) in TREE {
            let lists = |above| {
                let mut all = TREE.iter().filter(|(folder, _, _)| folder == above);
                all.any(|(_, _, items)| items.iter().any(|(it, _)| *it == format!("{name}/")))
            };
            assert!(above.is_empty() || lists(above), "{name}");
            for item in items.iter().filter_map(|(name, _)| name.strip_suffix('/')) {
                assert!(known(item).is_some(), "{item}");
            }
        }
        let mut it = Little::new("Camera");
        let was = it.folders.clone();
        for command in [Command::Duplicate, Command::CompressZip, Command::Trash] {
            it.run(command);
            assert_ne!(it.folders, was);
        }
        for _ in 0..3 {
            it.run(Command::Undo);
        }
        assert_eq!(it.folders, was);
    }
}
