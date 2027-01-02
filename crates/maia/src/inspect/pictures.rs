//! The small pictures of files and the icons of the desktop's theme: what lists ask for, and what
//! is there to be drawn.
//!
//! A list says which of its items are on the screen. Only for those, and a few beyond each end,
//! are pictures made; what scrolls out of sight before its turn is not made at all.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use maia_base::paths::Known;
use maia_base::{Wake, can};
use maia_config::Settings;
use maia_desktop::mime::{Catalogue, Shape};
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_media::icons::{
    self, GenericNames, IconFolders, IconNames, Icons, SystemIcon, configured_theme, pixels_for,
    special_folders,
};
use maia_media::thumbnail::{
    Maker, Sources, Thumbnail, Thumbnails, USUAL_BUDGET, Wanted, side_for,
};
use maia_ui::Style;
use rune::Pixels;

use super::signs::ROW;
use super::textures::Textures;
use crate::app::App;
use crate::engines::Surroundings;
use crate::list::Mode;
use crate::manner;
use crate::panels::Id;
use crate::views::stack;

/// What the pictures of the window that are kept may take.
const MEGABYTE: usize = 1 << 20;

/// A list on the screen, by its tab.
struct Seen {
    /// The places of its items that can be seen.
    places: Range<usize>,
    /// What was asked for last.
    asked: Option<Asked>,
}

/// The pictures that a list asks for.
#[derive(PartialEq)]
struct Asked {
    /// The state of the list.
    version: u64,
    places: Range<usize>,
    /// The place whose picture is wanted before all others.
    first: usize,
    side: u32,
    /// Whether there are any at all.
    allowed: bool,
    /// Whether texts are shown by their first page.
    pages: bool,
}

impl Asked {
    /// The places among `count` in the order in which their pictures are made: those in sight from
    /// the first outwards, then half a screen beyond them, to be ready before they come.
    fn places(&self, count: usize) -> Vec<usize> {
        let more = self.places.len().div_ceil(2);
        let all = self.places.start.saturating_sub(more)..(self.places.end + more).min(count);
        let mut all: Vec<usize> = all.collect();
        all.sort_by_key(|place| (!self.places.contains(place), place.abs_diff(self.first)));
        all
    }

    /// How large the picture at `place` is made. One that is very large is so only in the middle
    /// of a stack: of the cards further off little is seen, and they would take all the memory.
    fn side_of(&self, place: usize) -> u32 {
        if place.abs_diff(self.first) <= NEAR {
            self.side
        } else {
            self.side.min(FAR_SIDE)
        }
    }
}

/// How far from the first place pictures are as large as they can be, and how large they are
/// further off.
const NEAR: usize = 2;
const FAR_SIDE: u32 = 512;

/// What the desktop calls the icons of files and folders.
struct Names {
    generic: GenericNames,
    special: Vec<(PathBuf, &'static str)>,
    /// Where the person has the folders that everybody has.
    known: Vec<(PathBuf, Known)>,
    theme: Option<String>,
}

/// Small pictures and icons for the whole window.
pub struct Pictures {
    /// Makes thumbnails, for whoever needs one now and may wait for it.
    pub maker: Arc<Maker>,
    /// Those on the screen.
    pub thumbnails: Thumbnails,
    /// All pictures as they are drawn.
    pub textures: Textures,
    icons: Icons,
    names: Option<Names>,
    reading: Option<Receiver<Names>>,
    seen: HashMap<u64, Seen>,
    /// The tabs whose page asked for pictures.
    covers: Vec<u64>,
    /// The files whose pictures the dialog in front shows: two at most, and how large.
    over: Vec<(PathBuf, Option<SystemTime>)>,
    over_size: f32,
    /// Pixels to a point.
    density: f32,
    generation: u64,
    /// What was known of which folders have something in them when that was looked at last.
    filled: u64,
}

/// Whose icons files, folders and drives have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wears {
    /// Maia's signs.
    Ours,
    /// Those of the theme of the desktop.
    Theme,
    /// Those of the system, in Maia's own style and in that of Windows.
    System,
    /// Those of the Finder, for a dark window or a light one.
    Finder { dark: bool },
}

impl Wears {
    /// What `settings` ask for in a window that is `dark` or not.
    pub fn of(settings: &Settings, dark: bool) -> Self {
        match manner::worn(settings) {
            Style::Mac if settings.mac_icons => Self::Finder { dark },
            Style::Mac => Self::Ours,
            _ if !settings.system_icons => Self::Ours,
            _ if can::OWN_LOOK => Self::System,
            _ => Self::Theme,
        }
    }
}

/// Letters of the ending of a name that says of what kind something is, at most.
const ENDING: usize = 24;

/// The ending of `name` in small letters, without the dot; empty when there is none that could say
/// a kind.
pub(super) fn ending(name: &str) -> String {
    let end = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty());
    let end = end.map_or("", |(_, end)| end);
    let is_one = end.len() <= ENDING && !end.contains(char::is_whitespace);
    if is_one {
        end.to_lowercase()
    } else {
        String::new()
    }
}

/// Marks the pictures of the page of a tab, apart from those of its list.
const COVERS: u64 = 1 << 62;
/// Marks those of the dialog that is open.
const OVER: u64 = 1 << 63;

impl Pictures {
    /// Nothing is read or made before something is asked for.
    pub fn new(around: &Surroundings, catalogue: &Arc<Catalogue>, wake: &Wake) -> Self {
        let folders = &around.folders;
        let types = Arc::clone(catalogue);
        let data: Vec<PathBuf> = std::iter::once(&folders.data)
            .chain(&folders.data_dirs)
            .cloned()
            .collect();
        let maker = Arc::new(Maker::new(Sources {
            tools: around.tools.clone(),
            shared: around.thumbnails.clone(),
            scratch: around.ours.join("making"),
            data,
            type_of: Arc::new(move |name| {
                let types = types.types();
                types.of_name(name, Shape::File).to_owned()
            }),
        }));
        let icons = IconFolders::new(&folders.data, &folders.home, &folders.data_dirs);
        Self {
            thumbnails: Thumbnails::new(Arc::clone(&maker), wake.clone(), USUAL_BUDGET),
            maker,
            textures: Textures::default(),
            icons: Icons::new(icons, None, wake.clone()),
            names: None,
            reading: None,
            seen: HashMap::new(),
            covers: Vec::new(),
            over: Vec::new(),
            over_size: 0.0,
            density: 1.0,
            generation: 0,
            filled: 0,
        }
    }

    /// Pixels to a point of the window.
    pub fn density(&self) -> f32 {
        self.density
    }

    /// Whether the list of the tab `tab` shows small pictures at all.
    pub fn shows_in(&self, tab: u64) -> bool {
        let asked = self.seen.get(&tab).and_then(|seen| seen.asked.as_ref());
        asked.is_some_and(|asked| asked.allowed)
    }

    /// The thumbnail of a file for a square of `size` points, or one of another size meanwhile.
    pub fn thumbnail(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        size: f32,
    ) -> Option<Thumbnail> {
        self.thumbnails.get(path, modified, self.side(size))
    }

    /// The side in pixels that a thumbnail for `size` points is made in.
    pub fn side(&self, size: f32) -> u32 {
        side_for(size * self.density)
    }

    /// The icon that an item at `path` has in the set that is worn, `None` as long as there is none
    /// and Maia's sign stands for it. `label` is the place of its colour label, which only the
    /// folders of the Finder show.
    pub fn icon_of(
        &self,
        wears: Wears,
        catalogue: &Catalogue,
        item: &Item<'_>,
        path: &Path,
        (size, label): (f32, Option<usize>),
    ) -> Option<Pixels> {
        match wears {
            Wears::Ours => None,
            Wears::Theme => self.icon_of_theme(catalogue, item, path, size),
            Wears::System => self.icon_of_system(item, path, size),
            Wears::Finder { dark } => self.icon_of_finder(item, path, (size, label), dark),
        }
    }

    fn icon_of_theme(
        &self,
        catalogue: &Catalogue,
        item: &Item<'_>,
        path: &Path,
        size: f32,
    ) -> Option<Pixels> {
        let names = self.names.as_ref()?;
        let names = if item.is_folder() {
            IconNames::of_folder(path, item.is_link(), &names.special)
        } else {
            let types = catalogue.types();
            let mime = types.of_name(&item.text(), crate::knowledge::shape(item));
            IconNames::of_file(mime, item.is_program(), &names.generic)
        };
        self.icon(&names, size)
    }

    /// The icon that the system itself has for an item at `path`, `None` as long as it is not
    /// there.
    fn icon_of_system(&self, item: &Item<'_>, path: &Path, size: f32) -> Option<Pixels> {
        if item.is_folder() {
            let place = self.known_at(path).map(SystemIcon::Place);
            return self.icon_worn(Wears::System, &place.unwrap_or(SystemIcon::Folder), size);
        }
        let name = item.text();
        let end = name.rsplit_once('.').map_or("", |(_, end)| end);
        let end = end.to_lowercase();
        let own = matches!(end.as_str(), "exe" | "lnk").then(|| {
            let icon = SystemIcon::Own(path.to_owned(), time_of(item.modified()));
            self.icon_worn(Wears::System, &icon, size)
        });
        // What brings its own shows that of its kind until it is there.
        own.flatten()
            .or_else(|| self.icon_worn(Wears::System, &SystemIcon::Kind(end), size))
    }

    /// The icon that the Finder shows for an item at `path`. Until the one of this very thing is
    /// drawn there is the one that all of its kind have.
    fn icon_of_finder(
        &self,
        item: &Item<'_>,
        path: &Path,
        (size, label): (f32, Option<usize>),
        dark: bool,
    ) -> Option<Pixels> {
        let wears = Wears::Finder { dark };
        let of = |asked: SystemIcon| self.icon_worn(wears, &asked, size);
        let end = ending(&item.text());
        if !item.is_folder() {
            let is_program = end.is_empty() && item.is_program();
            let own = of(if is_program {
                SystemIcon::Program
            } else {
                SystemIcon::Kind(end)
            });
            return own.or_else(|| of(SystemIcon::Kind(String::new())));
        }
        let own = SystemIcon::Own(path.to_owned(), time_of(item.modified()));
        let own = of(own);
        if let Some(known) = self.known_at(path) {
            let own = own.or_else(|| of(SystemIcon::Place(known)));
            return own.or_else(|| of(SystemIcon::Folder));
        }
        // An application is no plain folder, not even for a moment.
        let is_application = end == "app";
        let own = own.or_else(|| {
            let label = label.filter(|_| !is_application);
            let labelled = label.and_then(|label| of(SystemIcon::Labelled(end.clone(), label)));
            labelled.or_else(|| of(SystemIcon::Package(end)))
        });
        own.or_else(|| (!is_application).then(|| of(SystemIcon::Folder))?)
    }

    /// Whether the folder `item` at `path` has the icon of any folder there, and not one of its own
    /// or of its kind.
    fn has_usual_icon(&self, wears: Wears, item: &Item<'_>, path: &Path, size: f32) -> bool {
        let has = |asked: SystemIcon| self.icon_worn(wears, &asked, size).is_some();
        let own = SystemIcon::Own(path.to_owned(), time_of(item.modified()));
        let end = ending(&item.text());
        let is_kind = self.known_at(path).is_none() && has(SystemIcon::Package(end));
        !is_kind && !has(own) && has(SystemIcon::Folder)
    }

    /// The icon that the Finder shows for `item` at `path` when that leads elsewhere, with the arrow
    /// on it. `None` for anything else, and until it is drawn.
    pub fn icon_of_link(
        &self,
        wears: Wears,
        item: &Item<'_>,
        path: &Path,
        size: f32,
    ) -> Option<Pixels> {
        (item.is_link() && matches!(wears, Wears::Finder { .. })).then_some(())?;
        let own = SystemIcon::Own(path.to_owned(), time_of(item.modified()));
        self.icon_worn(wears, &own, size)
    }

    /// The icon that the system has for `asked`, in the set that is worn. `None` as long as it is
    /// not there, and where that set is not of the system.
    pub fn icon_worn(&self, wears: Wears, asked: &SystemIcon, size: f32) -> Option<Pixels> {
        let side = pixels_for(size * self.density);
        let icon = match wears {
            Wears::Ours | Wears::Theme => None,
            Wears::System => self.icons.of_system(asked, side),
            Wears::Finder { dark } => self.icons.of_system_soon(asked, side, dark),
        };
        let icons::Icon { id, pixels } = icon?;
        Some(self.textures.of(id, &pixels))
    }

    /// Which of the folders that everybody has the person has at `path`, as far as that is read.
    pub fn known_at(&self, path: &Path) -> Option<Known> {
        let mut known = self.names.iter().flat_map(|names| &names.known);
        known.find(|(folder, _)| folder == path).map(|(_, it)| *it)
    }

    /// The icon with one of `names`, such as an application has, `None` as long as it is not
    /// there.
    pub fn icon(&self, names: &IconNames, size: f32) -> Option<Pixels> {
        let icons::Icon { id, pixels } = self.icons.get(names, pixels_for(size * self.density))?;
        Some(self.textures.of(id, &pixels))
    }

    /// Takes in what is new. True when something may be drawn differently.
    fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(names) = self
            .reading
            .as_ref()
            .and_then(|answer| answer.try_recv().ok())
        {
            self.reading = None;
            self.icons.set_theme(names.theme.clone());
            self.names = Some(names);
            changed = true;
        }
        let generation = self
            .thumbnails
            .generation()
            .wrapping_add(self.icons.generation());
        changed | (generation != std::mem::replace(&mut self.generation, generation))
    }

    /// Whether nothing is being made any more.
    #[cfg(any(test, feature = "pictures"))]
    pub fn is_idle(&self) -> bool {
        self.reading.is_none() && self.thumbnails.is_idle() && self.icons.is_idle()
    }
}

/// Whether a list shows small pictures of files of this kind: in rows only of what is a picture
/// itself, as a page is a white spot at that size.
fn shows(kind: Kind, size: f32) -> bool {
    size > ROW || matches!(kind, Kind::Picture | Kind::Video)
}

/// Whether macOS asks the person before a program looks into the folder at `path`, which is `known`
/// as one that everybody has: what programs keep, and the three folders with what is their own.
fn is_guarded(path: &Path, home: &Path, known: Option<Known>) -> bool {
    matches!(
        known,
        Some(Known::Desktop | Known::Documents | Known::Downloads)
    ) || path.starts_with(home.join("Library"))
}

/// The time of an item as files have it.
pub fn time_of(nanos: Option<i64>) -> Option<SystemTime> {
    let nanos = nanos?;
    let far = Duration::from_nanos(nanos.unsigned_abs());
    if nanos < 0 {
        UNIX_EPOCH.checked_sub(far)
    } else {
        UNIX_EPOCH.checked_add(far)
    }
}

impl App {
    /// The items at `places` of the list of the tab `tab` came into sight.
    pub fn list_seen(&mut self, panel: Id, tab: u64, places: Range<usize>) {
        let seen = &mut self.engines.pictures.seen;
        let seen = seen.entry(tab).or_insert(Seen {
            places: 0..0,
            asked: None,
        });
        seen.places = places;
        self.want_pictures(panel);
    }

    /// Asks for the small pictures of what is in sight in a panel, when that is not what was
    /// asked for last.
    fn want_pictures(&mut self, panel: Id) {
        let Some(tab) = self.tab_of(panel) else {
            return;
        };
        let stack = tab.mode() == Mode::Stack;
        let size = match tab.mode() {
            Mode::Tiles(size) => size,
            Mode::Stack => {
                stack::side(self.panels.get(panel).map_or([0.0; 2], |panel| panel.room))
                    * stack::PIXELS
            }
            _ => ROW,
        };
        let pictures = &self.engines.pictures;
        let side = pictures.side(size);
        let Some(seen) = pictures.seen.get(&tab.id) else {
            return;
        };
        // What kind of drive it is may be known later than what is on it.
        let drive = self.engines.drives.of(&tab.path);
        let asks = Asked {
            version: tab.version,
            places: seen.places.clone(),
            first: if stack {
                stack::middle(tab)
            } else {
                seen.places.start
            },
            side,
            pages: matches!(self.wears(), Wears::Finder { .. }),
            allowed: (tab.is_real() || tab.is_gathered) && self.settings.thumbnails_on(drive),
        };
        if seen.asked.as_ref() == Some(&asks) {
            return;
        }
        let wanted = asks
            .places(tab.view.items.len())
            .into_iter()
            .filter_map(|place| {
                let id = *tab.view.items.get(place)?;
                let item = tab.item(id)?;
                let can = if item.is_folder() {
                    stack && !item.is_link()
                } else {
                    let name = item.text();
                    shows(item.kind(), size)
                        && (pictures.thumbnails.can(&name) || self.shows_page(&name, size))
                };
                (can && item.special().is_none()).then_some(())?;
                Some(Wanted {
                    path: tab.path_of(id)?.into(),
                    modified: time_of(item.modified()),
                    side: asks.side_of(place),
                })
            });
        let wanted = if asks.allowed {
            wanted.collect()
        } else {
            Vec::new()
        };
        let id = tab.id;
        pictures.thumbnails.show(id, wanted);
        if let Some(seen) = self.engines.pictures.seen.get_mut(&id) {
            seen.asked = Some(asks);
        }
    }

    /// Whether the first page of the text called `name` stands for it in a square of `size` points:
    /// with the icons of the Finder, which has it so wherever it is larger than in a row.
    pub(super) fn shows_page(&self, name: &str, size: f32) -> bool {
        size > ROW
            && matches!(self.wears(), Wears::Finder { .. })
            && self.engines.pictures.thumbnails.has_page(name)
    }

    /// Whether the icon of the folder `item` at `path` shows that something is in it, as that of
    /// the Finder does. It is found out on another thread, and until then the folder looks empty.
    /// Nothing is asked of a folder for which macOS would ask the person.
    pub(super) fn shows_sheet(&self, item: &Item<'_>, path: &Path, size: f32) -> bool {
        let wears = self.wears();
        if item.is_link() || !matches!(wears, Wears::Finder { .. }) {
            return false;
        }
        let drive = self.engines.drives.of(path.parent().unwrap_or(path));
        let home = &self.engines.around.folders.home;
        let pictures = &self.engines.pictures;
        self.settings.thumbnails_on(drive)
            && !is_guarded(path, home, pictures.known_at(path))
            && pictures.has_usual_icon(wears, item, path, size)
            && matches!(self.engines.filled.ask(path), Some(Some(_)))
    }

    /// Asks for the small pictures that the page in front shows, for squares of `size` points.
    /// They are made until it closes.
    pub fn want_covers(&mut self, files: Vec<(Arc<Path>, Option<SystemTime>)>, size: f32) {
        let tab = self.tab().id;
        let pictures = &mut self.engines.pictures;
        let side = pictures.side(size);
        let wanted = files.into_iter().map(|(path, modified)| Wanted {
            path,
            modified,
            side,
        });
        pictures.thumbnails.show(tab | COVERS, wanted.collect());
        if !pictures.covers.contains(&tab) {
            pictures.covers.push(tab);
        }
    }

    /// Asks for the small pictures that the dialog in front shows, for squares of `size` points,
    /// as far as there are pictures of files where these are. They are made until it closes.
    pub fn want_over(&mut self, files: Vec<(PathBuf, Option<SystemTime>)>, size: f32) {
        self.engines.pictures.over = files;
        self.engines.pictures.over_size = size;
        self.want_those_over();
    }

    fn want_those_over(&self) {
        let pictures = &self.engines.pictures;
        let side = pictures.side(pictures.over_size);
        // What kind of drive it is may be known later, so it is asked every time.
        let wanted = pictures.over.iter().filter_map(|(path, modified)| {
            let drive = self.engines.drives.of(path.parent()?);
            let allowed = self.settings.thumbnails_on(drive);
            let name = path.file_name()?.to_string_lossy();
            (allowed && pictures.thumbnails.can(&name)).then(|| Wanted {
                path: path.as_path().into(),
                modified: *modified,
                side,
            })
        });
        pictures.thumbnails.show(OVER, wanted.collect());
    }

    /// Takes in new pictures and asks for what the lists on screen show now. True when something
    /// is to be drawn anew.
    pub fn poll_pictures(&mut self, density: f32) -> bool {
        let pictures = &mut self.engines.pictures;
        let mut changed = pictures.poll();
        // Lines and icons are drawn for the dots of the screen.
        changed |= pictures.density.to_bits() != density.to_bits();
        pictures.density = density;
        let filled = self.engines.filled.generation();
        changed |= std::mem::replace(&mut pictures.filled, filled) != filled;
        let front: Vec<(Id, u64)> = self
            .panels
            .iter()
            .filter(|panel| !panel.tab().hides_list())
            .map(|panel| (panel.id, panel.tab().id))
            .collect();
        let pictures = &mut self.engines.pictures;
        let thumbnails = &pictures.thumbnails;
        pictures.seen.retain(|tab, _| {
            let shown = front.iter().any(|(_, id)| id == tab);
            if !shown {
                thumbnails.show(*tab, Vec::new());
            }
            shown
        });
        let pages = &self.panels;
        pictures.covers.retain(|tab| {
            let shown = pages
                .iter()
                .any(|panel| panel.tab().id == *tab && panel.tab().page.is_some());
            if !shown {
                thumbnails.show(*tab | COVERS, Vec::new());
            }
            shown
        });
        for (panel, _) in front {
            self.want_pictures(panel);
        }
        if self.over.dialog.is_none() {
            self.engines.pictures.over.clear();
        }
        self.want_those_over();
        changed
    }

    /// What the settings say about pictures and icons holds from now on.
    pub fn pictures_known(&mut self) {
        let budget = self.settings.asset_cache_mb as usize * MEGABYTE;
        let pictures = &mut self.engines.pictures;
        pictures.thumbnails.set_budget(budget);
        // Whether they are made at all may be different now.
        for seen in pictures.seen.values_mut() {
            seen.asked = None;
        }
        let is_ours = Wears::of(&self.settings, false) == Wears::Ours;
        if is_ours || pictures.names.is_some() || pictures.reading.is_some() {
            return;
        }
        let folders = self.engines.around.folders.clone();
        let tools = self.engines.around.tools.clone();
        let trash = self.engines.around.bin.front();
        let reading = self.engines.long_errand(move || {
            let data: Vec<PathBuf> = std::iter::once(&folders.data)
                .chain(&folders.data_dirs)
                .cloned()
                .collect();
            let known = Known::ALL.into_iter().filter_map(|known| {
                let folder = known.of(&folders.home, &folders.config)?;
                Some((folder, known))
            });
            Names {
                generic: GenericNames::read(&data),
                special: special_folders(&folders.home, &folders.config, trash),
                known: known.collect(),
                theme: can::ICON_THEMES
                    .then(|| configured_theme(&tools, &folders.config))
                    .flatten(),
            }
        });
        self.engines.pictures.reading = Some(reading);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Stage;

    #[test]
    fn no_folder_is_looked_into_that_macos_guards() {
        let home = Path::new("/h");
        let is = |path: &str, known| is_guarded(Path::new(path), home, known);
        for known in [Known::Desktop, Known::Documents, Known::Downloads] {
            assert!(is("/h/Any", Some(known)), "{known:?}");
        }
        assert!(is("/h/Library", None) && is("/h/Library/Mail/V10", None));
        assert!(!is("/h/Movies", Some(Known::Videos)) && !is("/h/Work", None));
        assert!(!is("/Library/Fonts", None));
    }

    #[test]
    fn icons_of_the_finder_come_with_the_style_of_macos_alone() {
        let usual = Settings::default();
        let mut other = Settings::default();
        other.system_icons = true;
        let of_others = if can::OWN_LOOK {
            Wears::System
        } else {
            Wears::Theme
        };
        for played in [None, Some(Style::Windows), Some(Style::Mac)] {
            manner::play(played);
            assert_eq!(Wears::of(&usual, true), Wears::Ours, "{played:?}");
            assert_eq!(Wears::of(&other, true), of_others, "{played:?}");
        }
        for dark in [true, false] {
            let mut style = other.clone();
            style.mac_style = true;
            assert_eq!(Wears::of(&style, dark), Wears::Finder { dark });
            style.mac_icons = false;
            assert_eq!(Wears::of(&style, dark), Wears::Ours);
            manner::play(Some(Style::Windows));
            assert_eq!(Wears::of(&style, dark), of_others, "it has no such style");
            manner::play(Some(Style::Mac));
        }
        manner::play(None);
    }

    /// On macOS no desktop could answer, and a program that starts while Maia itself does may crash,
    /// which macOS then says of Maia.
    #[test]
    fn a_desktop_is_asked_for_its_icon_theme_only_where_it_has_one() {
        let mut stage = Stage::new(&["a.txt"]);
        let (_, asked) = stage.noting("gsettings");
        stage.app().settings.system_icons = true;
        stage.app().settings_changed();
        stage.rest();
        assert!(stage.app().engines.pictures.names.is_some());
        assert_eq!(asked.exists(), can::ICON_THEMES);
    }

    #[test]
    fn an_ending_is_what_can_say_a_kind() {
        for (name, end) in [
            ("a.TXT", "txt"),
            ("a.tar.gz", "gz"),
            (".profile", ""),
            ("Makefile", ""),
            ("a.", ""),
            ("1. What to do", ""),
            ("a.a-very-long-ending-of-nothing", ""),
        ] {
            assert_eq!(ending(name), end, "{name}");
        }
    }

    #[test]
    fn times_before_1970_are_times_too() {
        let later = time_of(Some(1_500_000_000)).unwrap();
        assert_eq!(later.duration_since(UNIX_EPOCH).unwrap().as_millis(), 1500);
        let earlier = time_of(Some(-1_500_000_000)).unwrap();
        assert_eq!(
            UNIX_EPOCH.duration_since(earlier).unwrap().as_millis(),
            1500
        );
        assert_eq!(time_of(None), None);
    }

    #[test]
    fn pictures_come_from_the_first_outwards_and_only_near_it_as_large_as_can_be() {
        let asks = Asked {
            version: 0,
            places: 10..16,
            first: 12,
            side: 1024,
            allowed: true,
            pages: false,
        };
        let places = asks.places(17);
        assert_eq!(places.get(..5), Some(&[12, 11, 13, 10, 14][..]));
        assert_eq!(
            places.get(6..),
            Some(&[9, 8, 16, 7][..]),
            "out of sight last"
        );
        assert_eq!(
            [12, 14, 15].map(|at| asks.side_of(at)),
            [1024, 1024, FAR_SIDE]
        );
    }

    #[test]
    fn rows_show_pictures_of_what_is_one() {
        assert!(shows(Kind::Picture, ROW) && shows(Kind::Video, ROW));
        assert!(!shows(Kind::Pdf, ROW) && shows(Kind::Pdf, 48.0));
    }
}
