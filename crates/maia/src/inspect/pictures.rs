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

use maia_base::Wake;
use maia_desktop::mime::{Catalogue, Shape};
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_media::icons::{
    GenericNames, Icon, IconFolders, IconNames, Icons, configured_theme, pixels_for,
    special_folders,
};
use maia_media::thumbnail::{
    Maker, Sources, Thumbnail, Thumbnails, USUAL_BUDGET, Wanted, side_for,
};
use rune::Pixels;

use super::signs::ROW;
use super::textures::Textures;
use crate::app::App;
use crate::engines::Surroundings;
use crate::list::Mode;
use crate::panels::Id;
use crate::views::stack;

/// What the pictures of the window that are kept may take.
const MEGABYTE: usize = 1 << 20;

/// A list on the screen, by its tab.
struct Seen {
    /// The places of its items that can be seen.
    places: Range<usize>,
    /// What was asked for last: the list's version, the places, the side, whether at all.
    asked: Option<(u64, Range<usize>, u32, bool)>,
}

/// What the desktop calls the icons of files and folders.
struct Names {
    generic: GenericNames,
    special: Vec<(PathBuf, &'static str)>,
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
            shared: around.cache.join("thumbnails"),
            scratch: around.cache.join("maia/making"),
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
        }
    }

    /// Pixels to a point of the window.
    pub fn density(&self) -> f32 {
        self.density
    }

    /// Whether the list of the tab `tab` shows small pictures at all.
    pub fn shows_in(&self, tab: u64) -> bool {
        let asked = self.seen.get(&tab).and_then(|seen| seen.asked.as_ref());
        asked.is_some_and(|asked| asked.3)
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

    /// The theme's icon for an item at `path`, `None` as long as it is not there.
    pub fn icon_of(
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

    /// The icon with one of `names`, such as an application has, `None` as long as it is not
    /// there.
    pub fn icon(&self, names: &IconNames, size: f32) -> Option<Pixels> {
        let Icon { id, pixels } = self.icons.get(names, pixels_for(size * self.density))?;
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
        self.reading.is_none() && self.thumbnails.is_idle()
    }
}

/// Whether a list shows small pictures of files of this kind: in rows only of what is a picture
/// itself, as a page is a white spot at that size.
fn shows(kind: Kind, size: f32) -> bool {
    size > ROW || matches!(kind, Kind::Picture | Kind::Video)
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
        let size = match tab.mode() {
            Mode::Tiles(size) => size,
            Mode::Stack => stack::side(self.panels.get(panel).map_or([0.0; 2], |panel| panel.room)),
            _ => ROW,
        };
        let pictures = &self.engines.pictures;
        let side = pictures.side(size);
        let Some(seen) = pictures.seen.get(&tab.id) else {
            return;
        };
        // What kind of drive it is may be known later than what is on it.
        let drive = self.engines.drives.of(&tab.path);
        let allowed = tab.is_real() && self.settings.thumbnails_on(drive);
        let asks = (tab.version, seen.places.clone(), side, allowed);
        if seen.asked.as_ref() == Some(&asks) {
            return;
        }
        let count = tab.view.items.len();
        let seen = seen.places.start.min(count)..seen.places.end.min(count);
        // Half a screen on either side is ready before it is scrolled to.
        let more = seen.len().div_ceil(2);
        let after = seen.end..(seen.end + more).min(count);
        let before = seen.start.saturating_sub(more)..seen.start;
        let wanted = seen.chain(after).chain(before.rev()).filter_map(|place| {
            let id = *tab.view.items.get(place)?;
            let item = tab.item(id)?;
            let fits = !item.is_folder() && item.special().is_none() && shows(item.kind(), size);
            if !fits || !pictures.thumbnails.can(&item.text()) {
                return None;
            }
            Some(Wanted {
                path: tab.path_of(id)?.into(),
                modified: time_of(item.modified()),
                side,
            })
        });
        let wanted = if allowed {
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
        let changed = pictures.poll();
        pictures.density = density;
        let front: Vec<(Id, u64)> = self
            .panels
            .iter()
            .filter(|panel| panel.tab().page.is_none())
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
        if self.dialog.is_none() {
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
        if !self.settings.system_icons || pictures.names.is_some() || pictures.reading.is_some() {
            return;
        }
        let folders = self.engines.around.folders.clone();
        let tools = self.engines.around.tools.clone();
        let trash = self.engines.around.trash.join("files");
        let reading = self.engines.long_errand(move || {
            let data: Vec<PathBuf> = std::iter::once(&folders.data)
                .chain(&folders.data_dirs)
                .cloned()
                .collect();
            Names {
                generic: GenericNames::read(&data),
                special: special_folders(&folders.home, &folders.config, trash),
                theme: configured_theme(&tools, &folders.config),
            }
        });
        self.engines.pictures.reading = Some(reading);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn rows_show_pictures_of_what_is_one() {
        assert!(shows(Kind::Picture, ROW) && shows(Kind::Video, ROW));
        assert!(!shows(Kind::Pdf, ROW) && shows(Kind::Pdf, 48.0));
    }
}
