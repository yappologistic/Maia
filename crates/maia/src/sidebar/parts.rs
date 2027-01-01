//! What stands in the sidebar, in its order, and where each of it leads.

use std::path::{Path, PathBuf};

use maia_base::names::shown;
use maia_desktop::network::{self, Login, is_address};
use maia_fs::fuzzy::Needle;
use maia_fs::smart::{SmartFolder, TIMELINE};
use rune::Icon;

use super::{Mark, RECENT};
use crate::app::App;
use crate::places::drives::Way;
use crate::places::volumes::Volume;
use crate::tab::Moment;

/// Where what a row leads to is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    /// In the tab that is used.
    Here,
    /// In a new tab in front.
    Apart,
    /// Where a press with the wheel opens folders.
    Aside,
}

/// Where a row leads. It is what a press keeps, so it is all its own.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    /// A folder, the page of the drives, or a drive that is mounted first.
    Path(PathBuf),
    /// A file or a folder that is a bookmark.
    Mark(PathBuf),
    /// The files that changed last.
    Timeline,
    /// A folder that a search fills.
    Smart(u64),
    /// Everything with a tag.
    Tag(String),
    /// A share or a device, which is opened first when it is not.
    Share(network::Place),
}

/// What a row is about, as far as it is drawn in its own way.
pub enum About<'a> {
    /// A folder everyone has, or one gone to lately.
    Folder(&'static Icon),
    /// A bookmark, its place among them, and what is known of it.
    Mark(usize, Mark),
    Timeline,
    Drive(&'a Volume),
    Share(&'a network::Place),
    Smart(&'a SmartFolder),
    Tag(&'a str),
}

/// A row.
pub struct Spot<'a> {
    /// What its element is called: no two are the same, also when they lead to one folder.
    pub key: String,
    pub name: String,
    /// The letters of the name that the filter found.
    pub lit: Vec<usize>,
    /// How well it fits what is typed.
    pub fits: i32,
    pub goal: Goal,
    pub about: About<'a>,
}

/// Rows under one name.
pub struct Part<'a> {
    /// What it is called in what is remembered. The first part has no name and never folds.
    pub key: &'static str,
    pub name: &'static str,
    /// How many rows it has when it is open and nothing is filtered.
    pub count: usize,
    pub spots: Vec<Spot<'a>>,
}

/// Whether the part `key` is open. All are while something is typed.
pub fn is_open(app: &App, key: &str) -> bool {
    let mut folded = app.saved.sidebar_collapsed.iter();
    app.sidebar.sieve().is_some() || !folded.any(|folded| folded == key)
}

/// The parts that have something in them, narrowed down to what is typed.
pub fn parts<'a>(app: &'a App) -> Vec<Part<'a>> {
    let needle = app.sidebar.sieve().map(Needle::new);
    let part = |key, name, mut spots: Vec<Spot<'a>>| {
        let count = spots.len();
        if let Some(needle) = &needle {
            spots.retain_mut(|spot| match needle.places(&spot.name) {
                Some((fits, lit)) => {
                    (spot.fits, spot.lit) = (fits, lit);
                    true
                }
                None => false,
            });
        }
        Part {
            key,
            name,
            count,
            spots,
        }
    };
    let mut parts = vec![
        part("", "", places(app)),
        part("bookmarks", "Bookmarks", bookmarks(app)),
        part("recents", "Recent", recents(app)),
        part(
            "storage",
            if app.look.is_mac() {
                "Locations"
            } else {
                "Drives"
            },
            drives(app),
        ),
        part("network", "Network", shares(app)),
        part("smart", "Smart Folders", smart(app)),
        part("tags", "Tags", tags(app)),
    ];
    parts.retain(|part| !part.spots.is_empty());
    for part in &mut parts {
        if !part.key.is_empty() && !is_open(app, part.key) {
            part.spots.clear();
        }
    }
    parts
}

fn spot(key: String, name: impl Into<String>, goal: Goal, about: About<'_>) -> Spot<'_> {
    Spot {
        key,
        name: name.into(),
        lit: Vec::new(),
        fits: 0,
        goal,
        about,
    }
}

fn places(app: &App) -> Vec<Spot<'_>> {
    let mut spots = Vec::new();
    for place in &app.sidebar.places {
        spots.push(spot(
            format!("place/{}", place.path.display()),
            &place.name,
            Goal::Path(place.path.clone()),
            About::Folder(place.icon),
        ));
        if place.path == app.engines.around.folders.home {
            let timeline = spot(
                "timeline".into(),
                "Timeline",
                Goal::Timeline,
                About::Timeline,
            );
            spots.push(timeline);
        }
    }
    spots
}

fn bookmarks(app: &App) -> Vec<Spot<'_>> {
    let marks = app.saved.bookmarks.iter().enumerate();
    marks
        .map(|(at, path)| {
            let mark = app.sidebar.mark(path);
            let name = if mark == Mark::File && !app.settings.show_ext {
                path.file_stem().map(shown)
            } else {
                None
            };
            spot(
                format!("mark/{}", path.display()),
                name.unwrap_or_else(|| app.name_of_path(path)),
                Goal::Mark(path.clone()),
                About::Mark(at, mark),
            )
        })
        .collect()
}

fn recents(app: &App) -> Vec<Spot<'_>> {
    if !app.settings.tracks_recents() {
        return Vec::new();
    }
    // What stands above them needs no second row.
    let stands = |path: &PathBuf| {
        app.saved.bookmarks.contains(path) || app.sidebar.places.iter().any(|it| it.path == *path)
    };
    let recent = app.sidebar.recent.iter();
    recent
        .filter(|path| !stands(path))
        .take(RECENT)
        .map(|path| {
            spot(
                format!("recent/{}", path.display()),
                app.name_of_path(path),
                Goal::Path(path.clone()),
                About::Folder(app.icon_of_path(path)),
            )
        })
        .collect()
}

/// Drives that are mounted, and those one takes along that could be. A drive that is a place
/// everyone has, or a share, stands there already.
fn drives(app: &App) -> Vec<Spot<'_>> {
    let is_elsewhere = |path: &Path| {
        app.sidebar.places.iter().any(|place| place.path == path) || app.share_at(path).is_some()
    };
    let comes_out = |volume: &Volume| volume.drive.as_ref().is_some_and(|drive| drive.removable);
    let volumes = app.sidebar.volumes.iter();
    volumes
        .filter(|volume| volume.is_mounted() || comes_out(volume))
        .filter(|volume| !is_elsewhere(&volume.path))
        .map(|volume| {
            spot(
                format!("drive/{}", volume.path.display()),
                &volume.name,
                Goal::Path(volume.path.clone()),
                About::Drive(volume),
            )
        })
        .collect()
}

fn shares(app: &App) -> Vec<Spot<'_>> {
    let shares = app.places.shares();
    shares
        .map(|share| {
            spot(
                format!("share/{}", share.address),
                &share.name,
                Goal::Share(share.clone()),
                About::Share(share),
            )
        })
        .collect()
}

fn smart(app: &App) -> Vec<Spot<'_>> {
    let smart = app.saved.smart.iter();
    smart
        .map(|smart| {
            spot(
                format!("smart/{}", smart.id),
                &smart.name,
                Goal::Smart(smart.id),
                About::Smart(smart),
            )
        })
        .collect()
}

fn tags(app: &App) -> Vec<Spot<'_>> {
    let tags = app.saved.tags.iter();
    tags.map(|tag| {
        spot(
            format!("tag/{tag}"),
            tag,
            Goal::Tag(tag.clone()),
            About::Tag(tag),
        )
    })
    .collect()
}

impl App {
    /// Whether the tab that is used shows what `goal` leads to.
    pub fn is_at(&self, goal: &Goal) -> bool {
        let tab = self.tab();
        let smart = tab.smart.as_ref();
        match goal {
            Goal::Path(path) | Goal::Mark(path) => smart.is_none() && tab.path == *path,
            Goal::Timeline => smart.is_some_and(|smart| smart.id == TIMELINE),
            Goal::Smart(id) => smart.is_some_and(|smart| smart.id == *id),
            Goal::Tag(tag) => smart.is_some_and(|smart| smart.tag.eq_ignore_ascii_case(tag)),
            Goal::Share(share) => {
                smart.is_none() && share.folder.as_deref() == Some(tab.path.as_path())
            }
        }
    }

    /// Goes where a row of the sidebar leads.
    pub fn go_to_goal(&mut self, goal: &Goal, open: Open) {
        let id = self.panels.active();
        let path = match goal {
            Goal::Mark(path) if open == Open::Here => {
                return self.go_or_show(id, path.clone());
            }
            Goal::Path(path) | Goal::Mark(path) => path.clone(),
            Goal::Timeline => {
                let Some(smart) = self.smart_of(TIMELINE) else {
                    return;
                };
                return self.go_filled(smart, open);
            }
            Goal::Smart(number) => {
                let Some(smart) = self.smart_of(*number) else {
                    return;
                };
                return self.go_filled(smart, open);
            }
            Goal::Tag(tag) => {
                let smart = self.smart_of_tag(tag);
                return self.go_filled(smart, open);
            }
            Goal::Share(share) => {
                let Some(folder) = &share.folder else {
                    let address = share.address.clone();
                    let way = match open {
                        Open::Here => Way::Here,
                        Open::Apart => Way::Tab(true),
                        Open::Aside => Way::Tab(false),
                    };
                    return self.connect(address, Login::default(), way);
                };
                folder.clone()
            }
        };
        match open {
            Open::Here => {
                self.go(id, Moment::new(path));
            }
            Open::Apart => self.new_tab(id, Moment::new(path), true),
            Open::Aside => self.new_tab(id, Moment::new(path), false),
        }
    }

    fn go_filled(&mut self, smart: SmartFolder, open: Open) {
        let id = self.panels.active();
        if open == Open::Here {
            self.open_smart(id, smart);
        } else {
            self.open_smart_apart(id, smart, open == Open::Apart);
        }
    }
}

/// What a share says of itself when the pointer rests on it.
pub fn about_share(share: &network::Place) -> String {
    let address = is_address(&share.address).then_some(share.address.as_str());
    let state = match &share.folder {
        Some(folder) => shown(folder),
        None if share.is_mounted => "It cannot be shown as a folder without gvfs-fuse".into(),
        None => "Press to connect".into(),
    };
    match address {
        Some(address) => format!("{address}\n{state}"),
        None => state,
    }
}
