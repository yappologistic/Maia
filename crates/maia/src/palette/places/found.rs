//! What there is to go to: known places, what lies in the folder being typed, and folders
//! found by their names anywhere.

use std::collections::HashSet;
use std::path::{Path, PathBuf, is_separator};

use maia_base::{names, paths};
use maia_fs::fuzzy::{Needle, Scratch};

use super::{ITSELF, Line, Places, Spot, fold_key, read_names};
use crate::app::App;
use crate::dialog::News;
use crate::finder::Finder;
use crate::panel::Panel;
use crate::places::volumes::Volume;

/// Recent files and folders among the places.
const RECENTS: usize = 10;
/// Rows of a folder, and of what is found anywhere: nobody goes through more, they type on.
const INSIDE: usize = 300;
const FOUND: usize = 200;
/// Items of the open tabs that are looked through for folders, at each letter.
const OPEN: usize = 50_000;
/// What is found first when it fits as well as others.
const SENT: i32 = 60;
const USED: i32 = 40;
const MARKED: i32 = 30;
const PLACE: i32 = 25;
const DRIVE: i32 = 10;
const SEEN: i32 = 5;
/// A name that begins with what is typed comes before one that only has its letters.
const BEGINS: i32 = 10_000;

impl Places {
    /// The drives; those that are not mounted only where going there mounts them.
    pub(super) fn drives<'a>(&self, app: &'a App) -> impl Iterator<Item = &'a Volume> + use<'a> {
        let picks = self.pick.is_some();
        let volumes = app.sidebar.volumes.iter();
        volumes.filter(move |volume| volume.is_mounted() || !picks)
    }

    /// The places by what they are.
    pub(super) fn all(&self, app: &App) -> Vec<Line> {
        let spots = |paths: &[PathBuf], most: usize, group| -> Vec<Spot> {
            let offered = paths.iter().filter(|path| self.offers(app, path));
            let offered = offered.take(most);
            offered.map(|path| self.made(app, path, group)).collect()
        };
        let sent = if self.pick.is_some() {
            spots(&app.saved.destinations, usize::MAX, "Sent to lately")
        } else {
            Vec::new()
        };
        let drives = self.drives(app).map(|drive| Spot {
            name: drive.name.clone(),
            within: String::new(),
            path: drive.path.clone(),
            folder: true,
            room: Some(drive.room.unwrap_or_default()),
            group: "Drives",
        });
        let places = app
            .sidebar
            .places
            .iter()
            .filter(|place| self.takes(app, &place.path, true));
        let places = places.map(|place| Spot {
            name: place.name.clone(),
            within: String::new(),
            path: place.path.clone(),
            folder: true,
            room: None,
            group: "Places",
        });
        let recents = spots(&app.saved.recents, RECENTS, "Recent");
        let bookmarks = spots(&app.saved.bookmarks, usize::MAX, "Bookmarks");
        let mut lines = Vec::new();
        for (name, spots) in [
            ("Sent to lately", sent),
            ("Recent", recents),
            ("Bookmarks", bookmarks),
            ("Drives", drives.collect()),
            ("Places", places.collect()),
        ] {
            if spots.is_empty() {
                continue;
            }
            let open = !app.saved.collapsed_groups.contains(&fold_key(name));
            lines.push(Line::Head(name, spots.len(), open));
            if open {
                lines.extend(spots.into_iter().map(Line::Place));
            }
        }
        lines
    }

    /// The folder that is typed, and what its last part begins with.
    pub(super) fn typed_folder(&self, app: &App) -> (PathBuf, String) {
        let path = app.expand(&self.text);
        let is_whole = path.parent().is_none() || self.text.trim() == "~";
        if self.text.ends_with(is_separator) || is_whole {
            return (path, String::new());
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let above = paths::above(&path).to_path_buf();
        (above, name.unwrap_or_default())
    }

    /// What is in the folder that is typed.
    pub(super) fn inside(&mut self, app: &mut App) -> Vec<Line> {
        let (folder, name) = self.typed_folder(app);
        self.read(&folder, app);
        let Some((_, names)) = self.folder.as_ref().filter(|(of, _)| *of == folder) else {
            // What was listed stays until the folder is read.
            return std::mem::take(&mut self.lines);
        };
        let needle = Needle::new(&name);
        let wanted = name.to_lowercase();
        let hidden = app.settings.show_hidden || name.starts_with('.');
        let mut scratch = Scratch::default();
        let mut ranked: Vec<(i32, &String, bool)> = names
            .iter()
            .filter(|(name, folder)| {
                (hidden || !name.starts_with('.')) && (*folder || self.pick.is_none())
            })
            .filter_map(|(name, folder)| {
                let score = needle.score(name.as_bytes(), &mut scratch)?;
                let begins = !wanted.is_empty() && name.to_lowercase().starts_with(&wanted);
                Some((score + if begins { BEGINS } else { 0 }, name, *folder))
            })
            .collect();
        // The one that is typed to its end, then those that fit best.
        let is_typed = |it: &String| *it == name;
        ranked.sort_by(|(one, first, folder), (other, second, of)| {
            (is_typed(second).cmp(&is_typed(first)))
                .then_with(|| other.cmp(one))
                .then_with(|| of.cmp(folder))
                .then_with(|| names::natural(first.as_bytes(), second.as_bytes()))
        });
        // A folder typed to its end is itself what is meant. Where nothing is in it, it may not
        // be there.
        let itself = (name.is_empty() && (self.pick.is_some() || !names.is_empty()))
            .then(|| self.made(app, &folder, ITSELF));
        let below = ranked
            .into_iter()
            .take(INSIDE)
            .map(|(_, name, is_folder)| Spot {
                name: name.clone(),
                within: String::new(),
                path: folder.join(name),
                folder: is_folder,
                room: None,
                group: "inside",
            });
        itself.into_iter().chain(below).map(Line::Place).collect()
    }

    /// Reads `folder`, away from the window.
    pub(super) fn read(&mut self, folder: &Path, app: &mut App) {
        if self.folder.as_ref().is_some_and(|(of, _)| of == folder) {
            // Another one is not asked for any more.
            self.reading = None;
            return;
        }
        if self.reading.as_deref() == Some(folder) {
            return;
        }
        self.reading = Some(folder.to_path_buf());
        let folder = folder.to_path_buf();
        app.later(
            move || {
                let names = read_names(&folder);
                (folder, names)
            },
            |app, (folder, names), _| {
                app.in_dialog(|finder: &mut Finder<Self>, app| {
                    let it = &mut finder.kind;
                    if it.reading.as_ref() != Some(&folder) {
                        return News::None;
                    }
                    it.reading = None;
                    it.folder = Some((folder, names));
                    it.look(app);
                    finder.begin();
                    News::Some
                });
            },
        );
    }

    /// The places that fit what is typed, wherever they are known from.
    pub(super) fn anywhere(&self, app: &App) -> Vec<Line> {
        let needle = Needle::new(&self.text);
        let mut scratch = Scratch::default();
        let mut seen = HashSet::new();
        let mut ranked: Vec<(i32, Spot)> = Vec::new();
        let mut add = |spot: Spot, bonus: i32| {
            if seen.contains(&spot.path) {
                return;
            }
            if let Some(score) = needle.score(spot.name.as_bytes(), &mut scratch) {
                seen.insert(spot.path.clone());
                ranked.push((score + bonus, spot));
            }
        };
        let less = |at: usize| i32::try_from(at).unwrap_or(USED).min(USED);
        let remembered = |paths: &[PathBuf]| -> Vec<Spot> {
            let offered = paths.iter().filter(|path| self.offers(app, path));
            offered.map(|path| self.made(app, path, "found")).collect()
        };
        if self.pick.is_some() {
            for (at, spot) in remembered(&app.saved.destinations).into_iter().enumerate() {
                add(spot, SENT - less(at));
            }
        }
        for spot in remembered(&app.saved.bookmarks) {
            add(spot, MARKED);
        }
        for (at, spot) in remembered(&app.saved.recents).into_iter().enumerate() {
            add(spot, USED - less(at));
        }
        for known in &app.sidebar.places {
            if self.takes(app, &known.path, true) {
                add(self.made(app, &known.path, "found"), PLACE);
            }
        }
        for drive in self.drives(app) {
            let mut spot = self.made(app, &drive.path, "found");
            (spot.name, spot.room) = (drive.name.clone(), Some(drive.room.unwrap_or_default()));
            add(spot, DRIVE);
        }
        let tabs = app.panels.iter().flat_map(Panel::tabs);
        let mut left = OPEN;
        for tab in tabs.filter(|tab| tab.is_real()) {
            let end = tab
                .listing
                .end()
                .min(u32::try_from(left).unwrap_or(u32::MAX));
            left = left.saturating_sub(end as usize);
            tab.listing.each(0..end, |_, item| {
                if item.is_folder() && needle.score(item.name(), &mut Scratch::default()).is_some()
                {
                    let path = item.path(&tab.path);
                    if self.takes(app, &path, true) {
                        add(self.made(app, &path, "found"), SEEN);
                    }
                }
            });
        }
        ranked.sort_by(|(one, spot), (other, second)| {
            other
                .cmp(one)
                .then_with(|| names::natural(spot.name.as_bytes(), second.name.as_bytes()))
        });
        let first = ranked.into_iter().take(FOUND);
        first.map(|(_, spot)| Line::Place(spot)).collect()
    }
}
