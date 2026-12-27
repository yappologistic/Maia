//! The shelf: files gathered from any number of folders, to be copied or moved together into one.
//!
//! It lives as long as the window, at the foot of the sidebar, or over the list where there is no
//! sidebar. It is seen while it holds something, and while files are dragged that could be put
//! there. What is no longer on the disk leaves it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use maia_base::names::shown;
use maia_ui::{Button, IconButton, Kind, Look, icons, line, style};
use rune::{El, ScrollSpec, Tx};

use super::bring::Way;
use super::carry::{Target, lands};
use super::common::{name, sign};
use crate::app::App;
use crate::pointer::Carried;
use crate::tab::Moment;

/// The most it holds: more than anybody gathers by hand, and few enough to look at one by one.
const MOST: usize = 5_000;
/// Rows seen at once. The rest are scrolled to.
const ROWS: usize = 6;
const ROW: f32 = 28.0;
/// The height of its name, of its buttons, and the room around them.
const HEAD: f32 = 34.0;
const FOOT: f32 = 44.0;
/// How wide it is over a list.
const WIDE: f32 = 260.0;

/// What is on it.
#[derive(Default)]
pub struct Shelf {
    items: Vec<Kept>,
    looking: Option<Receiver<Vec<Seen>>>,
}

struct Kept {
    path: PathBuf,
    /// Whether it is a folder, once that is known.
    folder: Option<bool>,
}

/// What the disk says of something on the shelf.
enum Seen {
    Gone(PathBuf),
    There { path: PathBuf, folder: bool },
}

impl Shelf {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Where everything on it is.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|it| it.path.clone()).collect()
    }

    /// Puts what is not there yet on it, and says how many those were.
    fn add(&mut self, items: Vec<Kept>) -> usize {
        let before = self.items.len();
        let mut known: HashSet<PathBuf> = self.items.iter().map(|it| it.path.clone()).collect();
        let new = items
            .into_iter()
            .filter(|item| known.insert(item.path.clone()));
        self.items.extend(new.take(MOST.saturating_sub(before)));
        self.items.len() - before
    }

    fn high(&self) -> f32 {
        if self.items.is_empty() {
            return HEAD;
        }
        #[expect(clippy::cast_precision_loss, reason = "there are six at most")]
        let rows = self.items.len().min(ROWS) as f32;
        HEAD + rows * ROW + FOOT
    }
}

impl App {
    /// Whether there is anything of the shelf to see.
    fn shows_shelf(&self) -> bool {
        !self.files.shelf.is_empty() || self.files.carry.is_some()
    }

    /// What it takes of the height of the sidebar.
    pub fn shelf_high(&self) -> f32 {
        if self.shows_shelf() {
            self.files.shelf.high() + style::GAP
        } else {
            0.0
        }
    }

    /// Puts what is chosen on the shelf.
    pub fn add_to_shelf(&mut self) {
        let paths = self.tab().targets();
        if !self.tab().is_real() {
            self.notices
                .say("Only files and folders on a disk go on the shelf");
        } else if paths.is_empty() {
            self.notices.say("Choose what to put on the shelf first");
        } else {
            self.put_on_shelf(paths);
        }
    }

    /// Puts `paths` on the shelf.
    pub fn put_on_shelf(&mut self, paths: Vec<PathBuf>) {
        let kept = paths
            .into_iter()
            .map(|path| Kept {
                folder: self.kind_here(&path),
                path,
            })
            .collect();
        if self.files.shelf.add(kept) == 0 {
            self.notices.say("On the shelf already");
        }
        self.look_at_new();
    }

    /// Brings all that is on the shelf into the folder shown. What is moved leaves the shelf, what
    /// is copied stays for the next folder.
    pub fn shelf_here(&mut self, way: Way) {
        if self.files.shelf.is_empty() {
            return self.notices.say("The shelf is empty");
        }
        let into = self.tab().path.clone();
        if !self.tab().is_real() || self.tab().smart.is_some() {
            return self.notices.say("Go to a folder to put them there");
        }
        let is_there = |path: &PathBuf| path.parent() == Some(into.as_path());
        let mut paths = self.files.shelf.paths();
        if way == Way::Move {
            paths.retain(|path| !is_there(path));
        }
        if paths.is_empty() {
            return self.notices.say("Everything on the shelf is here already");
        }
        // What is put on it meanwhile stays.
        let gone = match way {
            Way::Move => self.files.shelf.paths(),
            Way::Copy | Way::Link => Vec::new(),
        };
        self.bring_and(paths, into, way, move |app| {
            app.files.shelf.items.retain(|it| !gone.contains(&it.path));
        });
    }

    /// Takes everything off the shelf. The files stay where they are.
    pub fn clear_shelf(&mut self) {
        self.files.shelf.items.clear();
    }

    /// Whether `path` is a folder, when the list in front has it.
    pub(super) fn kind_here(&self, path: &Path) -> Option<bool> {
        let tab = self.tab();
        let id = *tab.listing.find([path]).first()?;
        tab.item(id).map(|item| item.is_folder())
    }

    /// Looks at the shelf when there is something on it that no list has shown.
    fn look_at_new(&mut self) {
        let mut items = self.files.shelf.items.iter();
        if items.any(|it| it.folder.is_none()) {
            self.look_at_shelf();
        }
    }

    /// Looks whether what is on the shelf is still there.
    pub fn look_at_shelf(&mut self) {
        let shelf = &mut self.files.shelf;
        if shelf.is_empty() || shelf.looking.is_some() {
            return;
        }
        let paths = shelf.paths();
        shelf.looking = Some(self.engines.errand(move || {
            let see = |path: PathBuf| match std::fs::symlink_metadata(&path) {
                // A drive that does not answer now may do so again.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Seen::Gone(path),
                _ => Seen::There {
                    folder: path.is_dir(),
                    path,
                },
            };
            paths.into_iter().map(see).collect()
        }));
    }

    /// Takes off what is gone. True when something was.
    pub fn poll_shelf(&mut self) -> bool {
        let shelf = &mut self.files.shelf;
        let seen = shelf.looking.as_ref().map(Receiver::try_recv);
        let seen = match seen {
            None | Some(Err(std::sync::mpsc::TryRecvError::Empty)) => return false,
            Some(seen) => seen.unwrap_or_default(),
        };
        shelf.looking = None;
        let mut folders = HashMap::new();
        let mut gone = HashSet::new();
        for seen in seen {
            match seen {
                Seen::Gone(path) => drop(gone.insert(path)),
                Seen::There { path, folder } => drop(folders.insert(path, folder)),
            }
        }
        let before = shelf.items.len();
        shelf.items.retain(|it| !gone.contains(&it.path));
        let mut is_new = shelf.items.len() != before;
        for item in &mut shelf.items {
            let folder = folders.get(&item.path).copied();
            if folder.is_some() && folder != item.folder {
                (item.folder, is_new) = (folder, true);
            }
        }
        // What came while it was looked.
        self.look_at_new();
        is_new
    }
}

/// The shelf, `wide` points wide, when there is anything of it to see.
pub fn shelf(app: &App, wide: f32) -> Option<El> {
    if !app.shows_shelf() {
        return None;
    }
    let look = &app.look;
    let c = &look.colors;
    let shelf = &app.files.shelf;
    let count = shelf.items.len();
    let card = rune::col()
        .key("shelf")
        .size(wide, shelf.high())
        .radius(look.corner(style::SHEET))
        .fill(c.sheet)
        .clip_soft(0.0)
        .role("region")
        .label("Shelf");
    let card = lands(app, card, Target::Shelf);
    let head = head(look, count);
    if count == 0 {
        return Some(card.child(head));
    }
    let head = carried(head, None, false);
    let rows = shelf.items.iter().map(|it| row(app, it));
    let list = rune::col()
        .key("shelf/list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(6.0)
        .scroll(ScrollSpec::default())
        .children(rows);
    Some(card.child(head).child(list).child(foot(app)))
}

/// What the shelf is called, how much is on it, and a button that takes all of it off.
fn head(look: &Look, count: usize) -> El {
    let c = &look.colors;
    let words = if count == 0 {
        "Put on the Shelf"
    } else {
        "Shelf"
    };
    let head = rune::row()
        .key("shelf/all")
        .h(HEAD)
        .w_full()
        .pl(12.0)
        .pr(4.0)
        .gap(8.0)
        .items_center()
        .child(rune::icon(&icons::LAYERS, 16.0).color(c.quiet))
        .child(
            line(words, style::LABEL, c.ink)
                .truncate()
                .shrink()
                .min_w(0.0),
        );
    if count == 0 {
        return head;
    }
    head.child(line(maia_base::say::number(count as u64), style::META, c.quiet).grow(1.0))
        .child(
            IconButton::new(look, "shelf/clear", &icons::X, "Clear the shelf")
                .size(24.0)
                .on_press(|app: &mut App, _: &mut Tx| app.clear_shelf())
                .el(),
        )
}

/// The buttons that bring all that is on it into the folder in front.
fn foot(app: &App) -> El {
    let look = &app.look;
    let here = app.tab().is_real() && app.tab().smart.is_none();
    let button = |key, words, way, kind| {
        Button::new(look, key, words)
            .kind(kind)
            .off(!here)
            .on_press(move |app: &mut App, _: &mut Tx| app.shelf_here(way))
            .el()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    };
    rune::row()
        .h(FOOT)
        .w_full()
        .px(8.0)
        .gap(6.0)
        .items_center()
        .child(button("shelf/copy", "Copy Here", Way::Copy, Kind::Plain))
        .child(button("shelf/move", "Move Here", Way::Move, Kind::Main))
}

/// The shelf over the list, for a window without a sidebar.
pub fn loose(app: &App) -> Option<El> {
    let place = shelf(app, WIDE)?.pin(
        Some(style::GAP + 8.0),
        None,
        None,
        Some(style::GAP + style::FOOT + 4.0),
    );
    Some(app.look.float(place, style::SHEET))
}

fn row(app: &App, it: &Kept) -> El {
    let look = &app.look;
    let c = &look.colors;
    let (path, off) = (it.path.clone(), it.path.clone());
    let key = it.path.display();
    let row = rune::row()
        .key(format!("shelf/{key}"))
        .h(ROW)
        .w_full()
        .pl(6.0)
        .pr(2.0)
        .gap(8.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .hover_group()
        .role("button")
        .label(format!("Show {}", name(&it.path)))
        .child(sign(look, &it.path, it.folder == Some(true), 16.0))
        .child(
            line(name(&it.path), style::TEXT, c.ink)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            IconButton::new(
                look,
                format!("shelf/off/{key}"),
                &icons::X,
                "Take off the shelf",
            )
            .size(24.0)
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.files.shelf.items.retain(|it| it.path != off);
            })
            .el()
            .group_opacity(0.0, 1.0),
        );
    let row = look
        .answers(row, None)
        .help(shown(&it.path))
        .on_press(move |app: &mut App, _: &mut Tx| app.show_file(&path));
    carried(row, Some(it.path.clone()), it.folder == Some(true))
}

/// `el`, which carries `path`, a folder or not, when it is dragged, or all that is on the shelf.
fn carried(el: El, path: Option<PathBuf>, is_folder: bool) -> El {
    super::carry::carries_what(el, move |app| {
        Some(Carried {
            paths: match &path {
                Some(path) => vec![path.clone()],
                None => app.files.shelf.paths(),
            },
            is_real: true,
            is_folder,
        })
    })
}

impl App {
    /// Goes to the folder of `path` and chooses it there.
    pub fn show_file(&mut self, path: &Path) {
        let Some(folder) = path.parent() else { return };
        let id = self.panels.active();
        self.go(id, Moment::at(folder.to_path_buf(), path.to_path_buf()));
    }
}
