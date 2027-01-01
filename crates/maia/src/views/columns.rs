//! The folders beside the one that a tab shows as columns.
//!
//! The tab is the column being worked in: its folder, what is chosen, its filter and every
//! command are the tab's, as in any other view. To its left stand the folders on the way to it,
//! to its right the folder that the keyboard is at. Each of those is a [`Tab`] that no panel has,
//! so that it reads, orders and hides files as the tab does, off the thread that draws.

mod draw;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use maia_fs::look::{GroupBy, ViewSettings};
use maia_fs::view::View;
use rune::{ScrollPos, Tx};

pub use draw::{columns, lay};

use crate::app::App;
use crate::list::{self, Mode};
use crate::panel::Panel;
use crate::panels::Id;
use crate::place;
use crate::tab::{Moment, Reach, Rules, Step, Tab, Workshop};

/// The width of a column at the usual spacing: thirty characters of a name.
const WIDE: f32 = 236.0;
/// The same in the style of macOS, as Finder has them at first.
const MAC_WIDE: f32 = 245.0;
/// Columns that are kept after they left the strip, so that going back and forth is instant. More
/// would be read again in the time it takes to look at them.
const SPARE: usize = 6;

/// A folder beside the one the tab shows.
struct Side {
    tab: Tab,
    /// The turn at which it was last on screen.
    used: u64,
    /// The folder in it that leads on, and the list it was looked up in.
    next: Option<(PathBuf, u64)>,
    /// Its number in the listing.
    leads: Option<u32>,
    /// It is to be scrolled to the folder that leads on.
    due: bool,
}

/// The columns beside the list of a tab.
#[derive(Default)]
pub struct Strip {
    sides: Vec<Side>,
    /// The folders on the way to the tab's, the first one first.
    way: Vec<PathBuf>,
    /// The folder the keyboard is at.
    ahead: Option<PathBuf>,
    /// Where the tab was at the last turn, and whether its list was that of the folder itself.
    at: PathBuf,
    plain: bool,
    turn: u64,
    /// How far along the strip is, and how much of it is seen, in points.
    far: f32,
    wide: f32,
    /// What it was last moved for: how many columns, and how wide each.
    laid: (usize, f32),
    /// It is to be moved so that what matters is seen.
    due: bool,
    /// A press in a column brought the tab there: the column stays under the pointer, for the
    /// second press of two, though the strip has become shorter.
    held: bool,
    /// Room after the last column that lets it stay.
    beyond: f32,
    /// The first item is chosen once it is read.
    first: bool,
}

/// How the folders beside are listed: as the tab's, but never in groups or without folders, since
/// those are the way on.
fn beside(settings: &ViewSettings) -> ViewSettings {
    ViewSettings {
        group: GroupBy::None,
        only_types: Vec::new(),
        show_folders: true,
        ..settings.clone()
    }
}

/// The folders from `root` to the one that `path` is in.
fn way(root: &Path, path: &Path) -> Vec<PathBuf> {
    let above = path.ancestors().skip(1);
    let mut way: Vec<PathBuf> = above
        .take_while(|folder| folder.starts_with(root))
        .map(Path::to_path_buf)
        .collect();
    way.reverse();
    way
}

impl Strip {
    /// The folders shown now.
    pub(super) fn folders(&self) -> impl Iterator<Item = &PathBuf> {
        self.way.iter().chain(&self.ahead)
    }

    /// Only [`Strip::folders`] are watched from now on. One that was kept without being shown is
    /// read again when it is.
    pub(super) fn rewatched(&mut self, rules: &Rules, shop: &Workshop) {
        for side in &mut self.sides {
            let path = &side.tab.path;
            if self.way.contains(path) || self.ahead.as_ref() == Some(path) {
                side.tab.in_sight(rules, shop);
            } else {
                side.tab.leave_sight();
            }
        }
    }

    pub(super) fn changed(&mut self, folder: &Path, rules: &Rules, shop: &Workshop) {
        for side in &mut self.sides {
            side.tab.changed(folder, rules, shop);
        }
    }

    pub(super) fn refresh(&mut self) {
        self.sides.iter_mut().for_each(|side| side.tab.refresh());
    }

    /// The way here and the folder ahead, for drawing.
    fn shown(&self) -> (&[PathBuf], Option<&PathBuf>) {
        (&self.way, self.ahead.as_ref())
    }

    /// Room to leave after the last column.
    fn beyond(&self) -> f32 {
        self.beyond
    }

    /// The folder at `path`, and the number of the item in it that leads on.
    pub fn side(&self, path: &Path) -> Option<(&Tab, Option<u32>)> {
        let side = self.sides.iter().find(|side| side.tab.path == path)?;
        Some((&side.tab, side.leads))
    }

    /// Whether a folder in it is being read.
    #[cfg(any(test, feature = "pictures"))]
    pub(super) fn is_busy(&self) -> bool {
        let is_busy = |side: &Side| {
            !side.tab.is_ordered() || side.tab.is_busy() || side.tab.due_in().is_some()
        };
        self.sides.iter().any(is_busy) || self.first
    }

    fn known(&self, path: &Path) -> Option<&Tab> {
        let (tab, _) = self.side(path)?;
        (!tab.is_busy() && tab.trouble.is_none()).then_some(tab)
    }

    /// Takes in what was read. True when a column looks different.
    fn poll(&mut self, rules: &Rules, shop: &Workshop) -> bool {
        let mut changed = false;
        for side in &mut self.sides {
            changed |= side.tab.poll(rules, shop) && side.used == self.turn;
        }
        changed
    }

    /// Finds the folders that lead on in the columns to the left.
    fn mark_way(&mut self, own: &Path) {
        for (at, folder) in self.way.iter().enumerate() {
            let next = self.way.get(at + 1).map_or(own, PathBuf::as_path);
            let Some(side) = self.sides.iter_mut().find(|side| side.tab.path == *folder) else {
                continue;
            };
            if !side.tab.is_ordered() {
                // Its list is not there yet, and what is put into it would stand alone.
                continue;
            }
            let is_same = side
                .next
                .as_ref()
                .is_some_and(|(known, version)| known == next && *version == side.tab.version);
            if is_same {
                continue;
            }
            side.leads = side.tab.listing.find([next]).first().copied();
            if let Some(id) = side.leads {
                keep_listed(&mut side.tab, id);
                side.due = true;
            }
            side.next = Some((next.to_path_buf(), side.tab.version));
        }
    }

    /// Forgets the columns that were on screen the longest ago.
    fn forget(&mut self) {
        let mut old: Vec<u64> = self.sides.iter().map(|side| side.used).collect();
        old.retain(|used| *used != self.turn);
        if old.len() > SPARE {
            old.sort_unstable();
            let least = old.get(old.len() - SPARE).copied().unwrap_or(0);
            self.sides.retain(|side| side.used >= least);
        }
    }

    /// The same in the style of macOS: where not all columns have room the first one that is seen is
    /// whole, since its signs would be below the sidebar.
    fn whole_target(&self) -> f32 {
        let (to, wide) = (self.target(), self.laid.1);
        let own = self.way.len() as f32 * wide;
        ((to / wide - 0.01).ceil() * wide).clamp(0.0, own)
    }

    /// How far along the strip goes so that the tab's column is seen, and the one after it when
    /// there is room for both.
    fn target(&self) -> f32 {
        let (count, wide) = self.laid;
        let [own, all] = [self.way.len(), count].map(|at| at as f32 * wide);
        let until = if self.held { own + wide } else { all };
        let mut to = self.far;
        if until - to > self.wide {
            to = until - self.wide;
        }
        to = to.min(own);
        if self.held {
            to.max(0.0)
        } else {
            to.clamp(0.0, (all - self.wide).max(0.0))
        }
    }
}

/// Puts the item `id` in the list of `tab` though it is hidden: the way goes through it.
fn keep_listed(tab: &mut Tab, id: u32) {
    if tab.view.has(id) {
        return;
    }
    let Some(name) = tab.item(id).map(|item| item.text().to_lowercase()) else {
        return;
    };
    let is_after = |other: &u32| {
        tab.item(*other)
            .is_none_or(|item| !item.is_folder() || item.text().to_lowercase() > name)
    };
    let at = tab.view.items.iter().position(is_after);
    let at = at.unwrap_or(tab.view.items.len());
    let mut view: View = (*tab.view).clone();
    view.items.insert(at, id);
    tab.view = Arc::new(view);
}

impl App {
    /// The width of a column in a panel that is `room` wide.
    fn column_width(&self, room: f32) -> f32 {
        let wide = if self.look.is_mac() { MAC_WIDE } else { WIDE };
        (wide * self.look.room).round().min(room.max(60.0))
    }

    /// Where the columns begin for `path`: at the home folder, a drive or a share, whichever is
    /// nearest, so that what is above them does not say the same thing every time.
    fn first_column(&self, path: &Path) -> PathBuf {
        let home = &self.engines.around.folders.home;
        let drives = self.sidebar.volumes.iter().filter(|it| it.is_mounted());
        let shares = self.places.shares().filter_map(|it| it.folder.as_ref());
        let roots = drives.map(|it| &it.path).chain(shares).chain([home]);
        roots
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .cloned()
            .unwrap_or_else(|| maia_base::paths::top(path).into())
    }

    /// The folder that the keyboard is at in `tab`, when it can be looked into.
    fn folder_ahead(tab: &Tab) -> Option<PathBuf> {
        if tab.choice.marks.len() > 1 || tab.listing.root() != tab.path {
            return None;
        }
        let id = tab.choice.cursor.filter(|id| tab.view.has(*id))?;
        let is_folder = tab
            .item(id)
            .is_some_and(|item| item.is_folder() && !item.is_broken());
        let path = tab.path_of(id).filter(|_| is_folder)?;
        (place::unmounted(&path).is_none() && !place::is_drawn(&path)).then_some(path)
    }

    /// Brings the columns of the panel `id` up to date with its tab: which folders there are, and
    /// what was read of them. True when something on screen has changed.
    pub fn turn_strip(&mut self, id: Id) -> bool {
        let Some(tab) = self.tab_of(id) else {
            return false;
        };
        let (number, path) = (tab.id, tab.path.clone());
        if tab.mode() != Mode::Columns || tab.hides_list() {
            return self.views.strips.remove(&number).is_some();
        }
        let has_way = tab.smart.is_none() && !place::is_drawn(&path);
        let way = has_way.then(|| way(&self.first_column(&path), &path));
        let way = way.unwrap_or_default();
        let ahead = Self::folder_ahead(tab);
        let wanted = beside(&tab.settings);
        let status = tab.status().cloned();
        let mut strip = self.views.strips.remove(&number).unwrap_or_default();
        strip.turn += 1;
        if strip.at != path {
            self.strip_goes(id, &mut strip, &path);
        }
        strip.plain = self
            .tab_of(id)
            .is_some_and(|tab| !tab.is_busy() && !tab.flat && tab.trouble.is_none());
        // One folder ahead at a time: an arrow key held down over many of them reads the next
        // when the last is there.
        let is_waiting = strip
            .sides
            .iter()
            .any(|side| side.tab.is_busy() && !way.contains(&side.tab.path));
        for folder in way.iter().chain(ahead.as_ref().filter(|_| !is_waiting)) {
            if strip.side(folder).is_none() {
                let side = self.side(folder, &wanted);
                strip.sides.push(side);
            }
        }
        for side in &mut strip.sides {
            let is_shown = way.contains(&side.tab.path) || ahead.as_ref() == Some(&side.tab.path);
            if is_shown {
                side.used = strip.turn;
            }
            if side.tab.settings != wanted {
                side.tab.settings.clone_from(&wanted);
                side.tab.refresh();
            }
            let status = status.as_ref();
            let status = status.filter(|status| side.tab.path.starts_with(status.root()));
            side.tab.set_status(status.cloned(), false);
        }
        let mut changed = strip.poll(&self.rules, &self.engines.shop);
        let shown_before = (std::mem::replace(&mut strip.way, way), strip.ahead.take());
        strip.ahead = ahead;
        strip.mark_way(&path);
        strip.forget();
        let is_same = shown_before.0 == strip.way && shown_before.1 == strip.ahead;
        if !is_same {
            changed = true;
            strip.due = true;
        }
        self.views.strips.insert(number, strip);
        if !is_same {
            self.rewatch();
        }
        changed
    }

    /// A column for `folder`, which is being read.
    fn side(&mut self, folder: &Path, settings: &ViewSettings) -> Side {
        let number = self.number();
        let shop = &self.engines.shop;
        let mut tab = Tab::new(
            number,
            settings.clone(),
            &shop.wake,
            self.engines.read_archive(),
        );
        tab.go(
            Moment::new(folder.to_path_buf()),
            None,
            &self.rules,
            &self.engines.shop,
        );
        Side {
            tab,
            used: 0,
            next: None,
            leads: None,
            due: false,
        }
    }

    /// The tab of the panel `id` has gone from `strip.at` to `path`: the column it leaves shows
    /// what the tab knew, and the tab shows what the column there knew, until both are read.
    fn strip_goes(&mut self, id: Id, strip: &mut Strip, path: &Path) {
        let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
        let Some(tab) = self.tab_of(id) else { return };
        let settings = beside(&tab.settings);
        let left = (strip.plain && tab.listing.root() == strip.at).then(|| tab.known());
        if let Some(known) = left {
            let at = strip.at.clone();
            if strip.known(&at).is_none() {
                strip.sides.retain(|side| side.tab.path != at);
                let mut side = self.side(&at, &settings);
                side.tab.seed(known, &rules, &shop);
                strip.sides.push(side);
            }
        }
        let known = strip.known(path).map(Tab::known);
        if let (Some(known), Some(tab)) = (known, self.tab_of_mut(id)) {
            tab.seed(known, &rules, &shop);
        }
        strip.held = std::mem::take(&mut strip.held) && !strip.at.as_os_str().is_empty();
        strip.at = path.to_path_buf();
    }

    /// Takes in what columns read, and moves them so that what matters is seen.
    pub(super) fn poll_strips(&mut self, tx: &mut Tx) -> bool {
        let panels: Vec<(Id, u64)> = self
            .panels
            .iter()
            .map(|panel| (panel.id, panel.tab().id))
            .collect();
        self.views
            .strips
            .retain(|number, _| panels.iter().any(|(_, tab)| tab == number));
        let mut changed = false;
        for (id, number) in panels {
            changed |= self.turn_strip(id);
            changed |= self.choose_first(id, number);
            changed |= self.place_strip(number, tx);
        }
        changed
    }

    /// Chooses the first item of a folder that a key went into, once it is read.
    fn choose_first(&mut self, id: Id, number: u64) -> bool {
        let strip = self.views.strips.get_mut(&number);
        let Some(strip) = strip.filter(|strip| strip.first) else {
            return false;
        };
        let Some(tab) = self.panels.get_mut(id).map(Panel::tab_mut) else {
            return false;
        };
        if tab.view.items.is_empty() && tab.is_busy() || tab.listing.root() != tab.path {
            return false;
        }
        strip.first = false;
        if tab.choice.cursor.is_none() {
            tab.step(Step::First, Reach::One);
        }
        self.turn_strip(id);
        true
    }

    /// Moves the strip of the tab `number` so that what matters is seen. True when something else
    /// than its place has changed.
    fn place_strip(&mut self, number: u64, tx: &mut Tx) -> bool {
        let look = Rc::clone(&self.look);
        let panel = self.panels.iter().find(|panel| panel.tab().id == number);
        let seen = panel.map_or((0.0, 0.0), |panel| (panel.room[1], panel.under(&look)));
        let Some(strip) = self.views.strips.get_mut(&number) else {
            return false;
        };
        for side in strip.sides.iter_mut().filter(|side| side.due) {
            let Some(leads) = side.leads.filter(|_| side.used == strip.turn) else {
                continue;
            };
            side.due = false;
            let keys = [
                column_key(number, &side.tab.path),
                list::Keys::beside(number, &side.tab).key(leads),
            ];
            let laid = lay(&side.tab.view, &look);
            list::glance::bring(tx, keys, (&side.tab, &laid), leads, seen);
        }
        strip.laid.0 = strip.way.len() + 1 + usize::from(strip.ahead.is_some());
        let (count, wide) = strip.laid;
        if !strip.due || strip.wide <= 0.0 || wide <= 0.0 {
            return false;
        }
        strip.due = false;
        let is_whole = look.is_mac() && !strip.held;
        let to = if is_whole {
            strip.whole_target()
        } else {
            strip.target()
        };
        let past = (to + strip.wide - count as f32 * wide).max(0.0);
        let beyond = if strip.held || is_whole && to > 0.0 {
            past
        } else {
            0.0
        };
        strip.held = false;
        let key = strip_key(number);
        tx.scroll_to_instant(key, to, 0.0);
        (std::mem::replace(&mut strip.beyond, beyond) - beyond).abs() > f32::EPSILON
    }

    /// The strip of the tab `number` was moved, or got another size; its columns are `wide`.
    fn strip_moved(&mut self, number: u64, at: ScrollPos, wide: f32, tx: &mut Tx) {
        let Some(strip) = self.views.strips.get_mut(&number) else {
            return;
        };
        strip.far = at.offset[0];
        if (strip.wide, strip.laid.1) != (at.viewport[0], wide) {
            (strip.wide, strip.laid.1) = (at.viewport[0], wide);
            strip.due = true;
            tx.request_poll();
        }
        tx.live_only();
    }

    /// The column of `folder` in the tab `number` is `far` down now.
    fn side_moved(&mut self, number: u64, folder: &Path, far: f32) {
        let strip = self.views.strips.get_mut(&number);
        let side = strip.and_then(|strip| strip.sides.iter_mut().find(|it| it.tab.path == folder));
        if let Some(side) = side {
            side.tab.scroll = far;
        }
    }

    /// The strip beside the list of the tab `number`.
    pub fn strip_of(&self, number: u64) -> Option<&Strip> {
        self.views.strips.get(&number)
    }

    /// The folder in the last column of `tab` in the style of macOS, where that is the one that is
    /// chosen in it and its list is there.
    pub fn last_column(&self, tab: &Tab) -> Option<&Tab> {
        if !self.look.is_mac() || tab.mode() != Mode::Columns {
            return None;
        }
        let strip = self.strip_of(tab.id)?;
        strip.known(strip.ahead.as_ref()?)
    }

    /// Goes to a folder beside the list, with `item` chosen in it. What was pressed stays where
    /// it is on the screen.
    fn go_beside(&mut self, id: Id, folder: PathBuf, item: Option<PathBuf>) {
        self.panels.focus(id);
        let Some(number) = self.tab_of(id).map(|tab| tab.id) else {
            return;
        };
        if let Some(strip) = self.views.strips.get_mut(&number) {
            strip.held = true;
        }
        let to = match item {
            Some(item) => Moment::at(folder, item),
            None => Moment::new(folder),
        };
        self.go(id, to);
        if let Some(tab) = self.tab_of_mut(id) {
            tab.glance = None;
        }
    }

    /// Left or Right among the columns: to the folder this one is in, or into the folder that the
    /// keyboard is at. A file stays where it is.
    pub fn column_step(&mut self, into: bool) {
        let id = self.panels.active();
        if !into {
            return self.go_up(id);
        }
        if self.first_was_hidden() {
            return;
        }
        let tab = self.tab();
        let Some(at) = tab.at() else {
            return;
        };
        let Some((item, path)) = tab.item(at).zip(tab.path_of(at)) else {
            return;
        };
        if !item.is_folder() && !tab.is_archive(&item) {
            return;
        }
        let number = tab.id;
        self.go(id, Moment::new(path));
        if let Some(strip) = self.views.strips.get_mut(&number) {
            strip.first = true;
        }
    }
}

/// The key of the row of columns in the tab `number`.
fn strip_key(number: u64) -> String {
    format!("strip/{number}")
}

/// The key of the column of the folder at `path` in the tab `number`. It stays when the tab goes
/// there, and with it how far down the column is and which item is under the pointer.
pub fn column_key(number: u64, path: &Path) -> String {
    format!("column/{number}/{}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_begins_at_the_root_and_ends_before_the_folder_itself() {
        let folders = |root: &str, path: &str| -> Vec<String> {
            let way = way(Path::new(root), Path::new(path));
            way.iter().map(|it| it.display().to_string()).collect()
        };
        assert_eq!(folders("/h/ada", "/h/ada/a/b"), ["/h/ada", "/h/ada/a"]);
        assert_eq!(folders("/", "/usr/lib"), ["/", "/usr"]);
        assert_eq!(folders("/h/ada", "/h/ada"), [""; 0]);
        assert_eq!(folders("/", "/"), [""; 0]);
    }

    #[test]
    fn in_the_style_of_macos_the_first_column_that_is_seen_is_whole() {
        let to = |folders: usize, wide: f32| {
            let strip = Strip {
                way: vec![PathBuf::new(); folders],
                laid: (folders + 2, 200.0),
                wide,
                ..Strip::default()
            };
            strip.whole_target()
        };
        assert_eq!(to(0, 500.0), 0.0, "all of it fits");
        assert_eq!(to(3, 500.0), 600.0, "two of them are seen, and some room");
        assert_eq!(to(3, 600.0), 400.0, "three have just the room");
        assert_eq!(to(3, 150.0), 600.0, "the one that is worked in stays");
    }

    #[test]
    fn a_strip_moves_no_further_than_it_has_to() {
        let strip = |folders: usize, ahead: usize, far: f32, held: bool| {
            let strip = Strip {
                way: vec![PathBuf::new(); folders],
                laid: (folders + 1 + ahead, 200.0),
                wide: 500.0,
                far,
                held,
                ..Strip::default()
            };
            strip.target()
        };
        assert_eq!(strip(0, 1, 0.0, false), 0.0, "all of it fits");
        assert_eq!(strip(3, 1, 0.0, false), 500.0, "the last column is seen");
        assert_eq!(strip(3, 1, 500.0, false), 500.0);
        assert_eq!(strip(1, 1, 500.0, false), 100.0, "back to the left");
        assert_eq!(strip(1, 1, 200.0, true), 200.0, "what was pressed stays");
        assert_eq!(strip(1, 1, 400.0, true), 200.0, "unless it is not seen");
    }
}
