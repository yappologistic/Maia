//! Go To: every place there is, by name, and folders one after the other as a path is typed.
//! It finds where copies go as well.

mod found;

use std::collections::HashMap;
use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, PathBuf, is_separator};
use std::sync::Arc;

use maia_base::{mounts, paths, say};
use maia_ui::{IconButton, folder_sign, icons, line, style};
use rune::{El, Icon, Key, KeyEvent, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::files::sign;
use crate::find::rows;
use crate::finder::{self, Finder, Finds, How, Row, Shown};
use crate::panels::Id;
use crate::place;
use crate::places::computer::room_meter;
use crate::places::drives;

/// The group of the folder that is typed.
const ITSELF: &str = "itself";
/// Names read of a folder that is typed.
const NAMES: usize = 50_000;

/// Why a folder cannot be picked.
type Refuses = Arc<dyn Fn(&Path) -> Option<String> + Send + Sync>;

/// What happens with the folder that was picked.
type Picked = Box<dyn FnOnce(&mut App, PathBuf, &mut Tx)>;

/// Asks for a folder.
pub struct Pick {
    /// What it is for: "Copy “a.txt” To".
    pub title: String,
    /// What Return does, for the foot: "Copy here".
    pub yes: &'static str,
    /// Says why a folder won't do. It reads the disk, so it runs away from the window.
    pub refuses: Refuses,
    /// What happens with the folder.
    pub then: Picked,
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// Over some places: what they are, how many, and whether they are shown.
    Head(&'static str, usize, bool),
    /// A place.
    Place(Spot),
    /// Looks for what is typed among all files, which Go To does not know.
    Search,
}

/// A place in the list.
#[derive(Clone, Debug, PartialEq)]
struct Spot {
    name: String,
    /// The folder it is in, as `~/Documents`.
    within: String,
    path: PathBuf,
    folder: bool,
    /// Its room and what is free of it, for a drive.
    room: Option<[u64; 2]>,
    /// The group it is in: a place can be in more than one.
    group: &'static str,
}

/// What is in a folder: names, and whether each is a folder.
type Names = Vec<(String, bool)>;

/// What Go To lists.
pub struct Places {
    pick: Option<Pick>,
    text: String,
    lines: Vec<Line>,
    /// Whether what is remembered is still there, and is a folder. What is not in it is not
    /// known yet.
    there: HashMap<PathBuf, Option<bool>>,
    /// What was read of the folder that is typed, and the one being read.
    folder: Option<(PathBuf, Names)>,
    reading: Option<PathBuf>,
    /// What was typed before, and after going back.
    behind: Vec<String>,
    ahead: Vec<String>,
    /// What the field is to say, and the place that is marked then.
    retype: Option<String>,
    /// What the field was made to say, which is a plain path.
    plain: Option<String>,
    marks: Option<PathBuf>,
    /// What was chosen last and is looked at. The answer counts only for this very one: it may
    /// come when others are asked for.
    chosen: Option<Arc<Path>>,
    /// Why the folder chosen last won't do.
    refused: String,
}

impl Places {
    fn new(pick: Option<Pick>) -> Self {
        Self {
            pick,
            text: String::new(),
            lines: Vec::new(),
            there: HashMap::new(),
            folder: None,
            reading: None,
            behind: Vec::new(),
            ahead: Vec::new(),
            retype: None,
            plain: None,
            marks: None,
            chosen: None,
            refused: String::new(),
        }
    }

    fn spot(&self, at: usize) -> Option<&Spot> {
        match self.lines.get(at) {
            Some(Line::Place(spot)) => Some(spot),
            _ => None,
        }
    }

    /// Whether the one at `at` is the folder that is typed, not one in it.
    fn is_itself(&self, at: usize) -> bool {
        self.spot(at).is_some_and(|spot| spot.group == ITSELF)
    }

    /// Whether what is typed is a path, not a name to look for.
    fn is_path(&self) -> bool {
        paths::is_path(&self.text)
    }

    /// Asks which of the places remembered are still there. Those on a network are taken to be:
    /// a server that is gone would keep everyone waiting.
    fn check(app: &mut App) {
        let saved = &app.saved;
        let known = saved.recents.iter().chain(&saved.bookmarks);
        let known = known
            .chain(&saved.destinations)
            .filter(|path| !place::is_drawn(path));
        let known: Vec<PathBuf> = known.cloned().collect();
        app.later(
            move || {
                let mounts = mounts::all();
                let about = |path: PathBuf| {
                    if mounts::is_remote(&mounts, &path) {
                        return None;
                    }
                    let there = std::fs::metadata(&path).ok().map(|about| about.is_dir());
                    Some((path, there))
                };
                known
                    .into_iter()
                    .filter_map(about)
                    .collect::<HashMap<_, _>>()
            },
            |app, there, _| {
                app.in_dialog(|finder: &mut Finder<Self>, app| {
                    finder.kind.there = there;
                    finder.kind.look(app);
                    News::Some
                });
            },
        );
    }

    /// Whether `path`, which was remembered, is offered.
    fn offers(&self, app: &App, path: &Path) -> bool {
        let there = self.there.get(path).copied();
        there != Some(None) && self.takes(app, path, there.flatten().unwrap_or(true))
    }

    /// Whether `path` can be what is looked for.
    fn takes(&self, app: &App, path: &Path, folder: bool) -> bool {
        self.pick.is_none()
            || folder
                && !place::is_drawn(path)
                && place::unmounted(path).is_none()
                && !app.engines.around.bin.holds(path)
    }

    fn made(&self, app: &App, path: &Path, group: &'static str) -> Spot {
        let within = path.parent().filter(|_| !place::is_drawn(path));
        Spot {
            name: app.name_of_path(path),
            within: within.map(|above| app.short(above)).unwrap_or_default(),
            path: path.to_path_buf(),
            folder: self.there.get(path).copied().flatten().unwrap_or(true),
            room: None,
            group,
        }
    }

    /// Puts together what is listed.
    fn look(&mut self, app: &mut App) {
        self.lines = if self.text.trim().is_empty() {
            self.all(app)
        } else if self.is_path() {
            self.inside(app)
        } else if maia_desktop::network::is_address(&self.text) {
            Vec::new()
        } else {
            let mut lines = self.anywhere(app);
            if self.pick.is_none() {
                lines.push(Line::Search);
            }
            lines
        };
    }

    /// The field says `text` from now on; what it said can be gone back to.
    fn go_on(&mut self, text: String) {
        self.behind.push(std::mem::take(&mut self.text));
        self.ahead.clear();
        self.retype = Some(text);
    }

    /// The path of `folder` as it is typed to see what is in it.
    fn as_typed(app: &App, folder: &Path) -> String {
        let typed = app.typed_as(folder);
        if typed.ends_with(MAIN_SEPARATOR) {
            typed
        } else {
            typed + MAIN_SEPARATOR_STR
        }
    }

    /// Goes back to what was typed before, or on again.
    fn turn(&mut self, back: bool, app: &App) {
        let (from, to) = if back {
            (&mut self.behind, &mut self.ahead)
        } else {
            (&mut self.ahead, &mut self.behind)
        };
        if let Some(text) = from.pop() {
            self.marks = Some(app.expand(self.text.trim_end_matches(is_separator)));
            to.push(std::mem::take(&mut self.text));
            self.retype = Some(text);
        }
    }

    /// Goes to the folder that the one typed is in.
    fn above(&mut self, app: &App) {
        if !self.is_path() {
            return;
        }
        let here = app.expand(self.text.trim_end_matches(is_separator));
        if let Some(above) = here.parent() {
            let text = Self::as_typed(app, above);
            self.marks = Some(here);
            self.go_on(text);
        }
    }

    /// What was chosen: somewhere to go, a file to open, the folder that was asked for.
    fn take(
        &mut self,
        app: &mut App,
        path: PathBuf,
        folder: Option<bool>,
        how: How,
        tx: &mut Tx,
    ) -> News {
        if let Some(pick) = &self.pick {
            let refuses = Arc::clone(&pick.refuses);
            self.look_at(app, path, move |path| refuses(path), Self::picked);
            return News::Some;
        }
        let Some(folder) = folder else {
            // Typed by hand: it is looked at first.
            let about = |path: &Path| std::fs::metadata(path).map(|about| about.is_dir());
            self.look_at(
                app,
                path,
                about,
                move |it, app, path, folder, tx| match folder {
                    Ok(folder) => it.take(app, path, Some(folder), how, tx),
                    Err(error) => {
                        it.refused = say::error(&error);
                        News::Some
                    }
                },
            );
            return News::Some;
        };
        if !folder && how == How::Here {
            app.open_or_pick(app.panels.active(), path, tx);
            return News::Close;
        }
        app.show_found(path, folder, how)
    }

    /// Lets `ask` look at `path` away from the window, and gives the answer to `then` when that is
    /// what is waited for still.
    fn look_at<T: Send + 'static>(
        &mut self,
        app: &mut App,
        path: PathBuf,
        ask: impl FnOnce(&Path) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, &mut App, PathBuf, T, &mut Tx) -> News + 'static,
    ) {
        let chosen: Arc<Path> = path.into();
        self.chosen = Some(Arc::clone(&chosen));
        let asked = Arc::clone(&chosen);
        app.later(
            move || ask(&asked),
            move |app, answer, tx| {
                app.in_dialog(|finder: &mut Finder<Self>, app| {
                    let it = &mut finder.kind;
                    let is_it = |now: &mut Arc<Path>| Arc::ptr_eq(now, &chosen);
                    match it.chosen.take_if(is_it) {
                        Some(path) => then(it, app, path.to_path_buf(), answer, tx),
                        None => News::None,
                    }
                });
            },
        );
    }

    fn picked(&mut self, app: &mut App, path: PathBuf, why: Option<String>, tx: &mut Tx) -> News {
        if let Some(why) = why {
            self.refused = why;
            return News::Some;
        }
        if let Some(pick) = self.pick.take() {
            app.saved.note_destination(&path);
            app.keep_saved();
            (pick.then)(app, path, tx);
        }
        News::Close
    }

    /// Goes to the share at the address that is typed.
    fn connect(&self, app: &mut App, how: How) -> News {
        let Some((address, login)) = maia_desktop::network::typed(&self.text) else {
            return News::Some;
        };
        let way = if how == How::Here {
            drives::Way::Here
        } else {
            drives::Way::Tab(true)
        };
        app.connect(address, login, way);
        News::Close
    }
}

/// What is in `folder`. Nothing when it can't be read: the list is empty then, as it is for a
/// folder that is not there.
pub(super) fn read_names(folder: &Path) -> Names {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Names::new();
    };
    let entries = entries.flatten().take(NAMES);
    let about = |entry: std::fs::DirEntry| {
        let kind = entry.file_type().ok();
        let leads = || std::fs::metadata(entry.path()).is_ok_and(|about| about.is_dir());
        let folder = kind.is_some_and(|kind| kind.is_dir() || kind.is_symlink() && leads());
        // A name that is no text cannot be typed or shown, and is reached through the list.
        Some((entry.file_name().into_string().ok()?, folder))
    };
    entries.filter_map(about).collect()
}

fn fold_key(name: &str) -> String {
    format!("goto:{name}")
}

impl App {
    /// Opens Go To.
    pub fn go_to(&mut self) {
        self.show_places(Places::new(None));
    }

    /// Opens Go To in the folder that the panel `id` shows. All of its path is chosen: it can be copied, typed
    /// over, or gone on with.
    pub fn go_on_from_here(&mut self, id: Id) {
        self.panels.focus(id);
        let here = &self.tab().path;
        let typed = if place::is_drawn(here) || self.bin_at(here).is_some() {
            String::new()
        } else {
            Places::as_typed(self, here)
        };
        let mut places = Places::new(None);
        places.plain = (!typed.is_empty()).then(|| typed.clone());
        Places::check(self);
        let finder = Finder::with(places, &typed, self);
        self.show(finder.all_chosen());
    }

    /// Asks for a folder.
    pub fn pick_folder(&mut self, pick: Pick) {
        self.show_places(Places::new(Some(pick)));
    }

    /// The same over a dialog, which is there again afterwards.
    pub fn pick_folder_over(&mut self, pick: Pick) {
        let places = Places::new(Some(pick));
        Places::check(self);
        let finder = Finder::new(places, self);
        self.show_over(finder);
    }

    fn show_places(&mut self, places: Places) {
        Places::check(self);
        let finder = Finder::new(places, self);
        self.show(finder);
    }

    /// A path as the person types it: `~` is their home folder, `$NAME` what stands for it.
    pub fn expand(&self, typed: &str) -> PathBuf {
        paths::expand_at(typed, &self.engines.around.folders.home)
    }

    /// `path` as it is shown, with the home folder as `~`.
    pub fn short(&self, path: &Path) -> String {
        if let Some(name) = self.bin_at(path) {
            return name.into();
        }
        paths::short_at(path, &self.engines.around.folders.home)
    }

    /// `path` as it is typed, which [`App::expand`] takes back.
    pub fn typed_as(&self, path: &Path) -> String {
        let typed = paths::from_home(path, &self.engines.around.folders.home);
        typed.to_string_lossy().into_owned()
    }
}

impl Finds for Places {
    const KEY: &'static str = "goto";

    fn label(&self) -> String {
        match &self.pick {
            Some(_) => "Find a folder".into(),
            None => "Go to a folder or file".into(),
        }
    }

    fn title(&self) -> Option<String> {
        self.pick.as_ref().map(|pick| pick.title.clone())
    }

    fn icon(&self) -> &'static Icon {
        match (&self.pick, self.is_path()) {
            (Some(_), _) => &icons::FOLDER_INPUT,
            (None, true) => &icons::FOLDER,
            (None, false) => &icons::SEARCH,
        }
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn is_row(&self, at: usize) -> bool {
        !matches!(self.lines.get(at), None | Some(Line::Head(..)))
    }

    fn id(&self, at: usize) -> String {
        match self.lines.get(at) {
            Some(Line::Head(name, ..)) => format!("head/{name}"),
            Some(Line::Place(spot)) => format!("{}/{}", spot.group, spot.path.display()),
            Some(Line::Search) => "search".into(),
            None => String::new(),
        }
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown { typed, inks, .. } = shown;
        let look = &app.look;
        let c = &look.colors;
        let spot = match self.lines.get(at) {
            Some(Line::Place(spot)) => spot,
            Some(Line::Head(name, count, open)) => {
                return finder::folding(app, name, *count, *open);
            }
            Some(Line::Search) => {
                let words = format!("Search your home folder for “{}”", typed.trim());
                let sign = rune::icon(&icons::SEARCH, 16.0).color(inks.more);
                let name = line(words.clone(), style::TEXT, inks.name).shrink();
                return Row::new(words, vec![sign.a11y_hidden(), name]);
            }
            None => return finder::heading(app, "", 0),
        };
        let typed = if self.is_path() {
            typed.rsplit(is_separator).next().unwrap_or_default()
        } else {
            typed
        };
        let sign = if spot.room.is_some() {
            rune::icon(&icons::HARD_DRIVE, 16.0).color(inks.more)
        } else if !spot.folder {
            sign(look, &spot.path, false, 16.0)
        } else {
            match app.icon_of_path(&spot.path) {
                icon if icon.name == icons::FOLDER.name => folder_sign(look, 16.0, None, None),
                icon => rune::icon(icon, 16.0).color(inks.more),
            }
        };
        let mut parts = vec![
            sign.a11y_hidden(),
            rows::found(&spot.name, typed, style::TEXT, inks).shrink(),
        ];
        if !spot.within.is_empty() {
            let within = line(spot.within.clone(), style::META, inks.more)
                .truncate_head()
                .a11y_hidden();
            parts.push(rows::behind_name(within));
        }
        let mut label = spot.name.clone();
        if let Some(room) = spot.room
            && let Some(bar) = room_meter(look, room, c.faint)
        {
            let free = format!("{} free", say::size(room[1]));
            label = format!("{label}, {free}");
            parts.extend([
                rune::spacer(),
                line(free, style::META, inks.more).a11y_hidden(),
                rune::row().w(60.0).child(bar),
            ]);
        }
        if !spot.within.is_empty() {
            label = format!("{label}, {}", spot.within);
        }
        Row::new(label, parts)
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        // What comes from here is a plain path, whatever its names look like, and so is what is
        // written behind it.
        self.plain.take_if(|ours| !text.starts_with(ours.as_str()));
        let plain = match self.plain {
            Some(_) => None,
            None => paths::plain(text),
        };
        self.text = plain.unwrap_or_else(|| text.to_owned());
        self.refused.clear();
        self.look(app);
    }

    fn choose(&mut self, app: &mut App, at: usize, how: How, tx: &mut Tx) -> News {
        if let Some(Line::Head(name, ..)) = self.lines.get(at) {
            let key = fold_key(name);
            let folded = &mut app.saved.collapsed_groups;
            match folded.iter().position(|known| *known == key) {
                Some(at) => drop(folded.remove(at)),
                None => folded.push(key),
            }
            app.keep_saved();
            self.look(app);
            return News::Some;
        }
        if self.lines.get(at) == Some(&Line::Search) {
            app.search_everywhere(self.text.trim());
            return News::Some;
        }
        let Some(spot) = self.spot(at) else {
            return News::None;
        };
        let (path, folder) = (spot.path.clone(), spot.folder);
        self.take(app, path, Some(folder), how, tx)
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, tx: &mut Tx) -> News {
        let mods = event.mods;
        match &event.key {
            Key::Tab if !mods.shift => {
                // The folder that is typed is looked into already.
                let at = at.map(|at| at + usize::from(self.is_itself(at)));
                if let Some(spot) = at.and_then(|at| self.spot(at)).filter(|spot| spot.folder)
                    && !place::is_drawn(&spot.path)
                {
                    let text = Self::as_typed(app, &spot.path);
                    self.go_on(text);
                }
            }
            Key::Tab => self.above(app),
            Key::Left if mods.alt => self.turn(true, app),
            Key::Right if mods.alt => self.turn(false, app),
            Key::Up if mods.alt => self.above(app),
            Key::Backspace if mods == rune::Mods::default() && self.is_path() => {
                let text = self.text.trim_end();
                if !text.ends_with(is_separator) || text.len() < 2 {
                    return News::None;
                }
                self.above(app);
            }
            Key::Enter if maia_desktop::network::is_address(&self.text) => {
                return self.connect(app, How::of(mods));
            }
            // Nothing in the list: what is typed may be there all the same.
            Key::Enter if at.is_none() && self.is_path() => {
                let path = app.expand(&self.text);
                return self.take(app, path, None, How::of(mods), tx);
            }
            _ => return News::None,
        }
        News::Some
    }

    fn retype(&mut self) -> Option<String> {
        let text = self.retype.take()?;
        self.plain = Some(text.clone());
        Some(text)
    }

    fn settled(&mut self) -> Option<usize> {
        let path = self.marks.clone()?;
        let is_it = |at: &usize| self.spot(*at).is_some_and(|spot| spot.path == path);
        let at = (0..self.count()).find(is_it)?;
        self.marks = None;
        Some(at)
    }

    fn waits(&self) -> bool {
        self.is_path() && self.reading.is_some()
    }

    fn nothing(&self, app: &App) -> El {
        if !self.refused.is_empty() {
            return finder::nothing(app, "");
        }
        let words = if maia_desktop::network::is_address(&self.text) {
            "Press Enter to connect"
        } else if self.reading.is_some() {
            ""
        } else if self.is_path() {
            "Nothing in that folder matches"
        } else {
            "No place matches. Type a path to go anywhere."
        };
        finder::nothing(app, words)
    }

    fn end(&self, app: &App) -> Vec<El> {
        let look = &app.look;
        let button = |key: &str, icon, label: &str, keys: &str, off: bool, way: Way| {
            IconButton::new(look, format!("goto/{key}"), icon, label)
                .keys(vec!["Alt".into(), keys.into()])
                .off(off)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.in_dialog(|finder: &mut Finder<Self>, app| {
                        finder.work(app, |places, app| {
                            match way {
                                Way::Back => places.turn(true, app),
                                Way::On => places.turn(false, app),
                                Way::Up => places.above(app),
                            }
                            News::Some
                        })
                    });
                })
                .el()
                .preserve_focus_on_press(true)
        };
        let still = self.behind.is_empty();
        vec![
            button("back", &icons::ARROW_LEFT, "Back", "Left", still, Way::Back),
            button(
                "on",
                &icons::ARROW_RIGHT,
                "Forward",
                "Right",
                self.ahead.is_empty(),
                Way::On,
            ),
            button(
                "up",
                &icons::ARROW_UP,
                "Folder Above",
                "Up",
                !self.is_path(),
                Way::Up,
            ),
        ]
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        match &self.pick {
            Some(pick) => vec![("Enter", pick.yes), ("Tab", "Look inside")],
            None => vec![
                ("Enter", "Open"),
                ("Tab", "Look inside"),
                ("Ctrl+Enter", "New tab"),
            ],
        }
    }

    fn about(&self, app: &App, _: Option<usize>) -> (String, bool) {
        if !self.refused.is_empty() {
            return (self.refused.clone(), true);
        }
        let listed = self
            .lines
            .iter()
            .filter(|line| matches!(line, Line::Place(_)));
        let count = listed.count();
        let words = if self.is_path() && count > 0 {
            app.short(&self.typed_folder(app).0)
        } else {
            String::new()
        };
        (words, false)
    }
}

/// A button beside the field.
#[derive(Clone, Copy)]
enum Way {
    Back,
    On,
    Up,
}
