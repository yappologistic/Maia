//! What the pointer does to the items of a list.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_config::settings::MiddleClick;
use rune::{El, Mods, PointerButton, PointerEvent, Tx};

use crate::app::App;
use crate::panels::{Edge, Id};
use crate::tab::{Moment, Tab};

/// Files that are being dragged in Maia.
#[derive(Clone, Debug)]
pub struct Carried {
    /// What they are.
    pub paths: Vec<PathBuf>,
    /// Whether they are on the disk. Other programs find nothing at a path inside an archive.
    pub is_real: bool,
    /// Whether it is a folder, when it is only one.
    pub is_folder: bool,
}

/// The item that the button went down on. A folder that is read again gives its items new numbers,
/// so what comes of the press asks where the file is now.
#[derive(Debug)]
pub struct Down {
    panel: Id,
    id: u32,
    path: PathBuf,
}

/// How far apart two clicks can be that are one thing, in points, across and down.
const SLIP: f32 = 4.0;
/// The same for a finger, as the bird flies. Both are what Rune goes by.
const FINGER_SLIP: f32 = 40.0;

/// Which clicks on items belong together. Rune counts those on one element, but the first of two can
/// open a folder or bring another list, and then the second is on another element.
#[derive(Debug, Default)]
pub struct Clicks {
    /// When and where the button went down, until something comes of it.
    down: Option<(f64, [f32; 2])>,
    /// The last click, when another can follow.
    first: Option<Click>,
    /// The one before, when the button is down for the second of two.
    before: Option<Click>,
    /// Whether the click that was made now is the second of two, the first of which opened something.
    is_spent: bool,
}

/// A click on an item.
#[derive(Debug)]
struct Click {
    /// When and where the button went down.
    at: (f64, [f32; 2]),
    path: PathBuf,
    /// Whether that opened it.
    opened: bool,
}

/// What a click is.
enum Count {
    First,
    /// The second of two on the same item, which the first did not open.
    Second,
    /// The second of two, the first of which opened something: it does nothing.
    Spent,
}

impl Clicks {
    /// The button, or a finger, goes down `at` a time and place. Two are one thing within `interval`
    /// seconds.
    pub fn down(&mut self, at: (f64, [f32; 2]), interval: f64, finger: bool) {
        // More than one part of the window can tell of the same.
        if self.down == Some(at) {
            return;
        }
        let (now, [x, y]) = at;
        let first = self.first.take();
        self.before = first.filter(|first| {
            let (then, [was_x, was_y]) = first.at;
            let (across, down) = ((x - was_x).abs(), (y - was_y).abs());
            let is_near = if finger {
                across.hypot(down) <= FINGER_SLIP
            } else {
                across <= SLIP && down <= SLIP
            };
            now - then <= interval && is_near
        });
        (self.down, self.is_spent) = (Some(at), false);
    }

    /// Whether the click that is made now is the second of two, the first of which opened something.
    pub fn is_spent(&mut self) -> bool {
        if self.before.as_ref().is_some_and(|before| before.opened) {
            (self.down, self.before, self.is_spent) = (None, None, true);
        }
        self.is_spent
    }

    /// The button came up on the item at `path`, which one click `opens`. `None` when nobody told
    /// that it went down.
    fn count(&mut self, path: &Path, opens: bool) -> Option<Count> {
        self.is_spent = false;
        let at = self.down.take()?;
        match self.before.take() {
            Some(before) if before.opened => {
                self.is_spent = true;
                return Some(Count::Spent);
            }
            Some(before) if before.path == path && !opens => return Some(Count::Second),
            _ => {}
        }
        self.first = Some(Click {
            at,
            path: path.to_path_buf(),
            opened: opens,
        });
        Some(Count::First)
    }
}

/// `el`, the item `id`, which the wheel opens elsewhere.
pub fn opens_aside(el: El, panel: Id, id: u32) -> El {
    // Only this hears of the wheel going down.
    el.on_any_press(move |app: &mut App, button, at: PointerEvent, _: &mut Tx| {
        let is_on = (0.0..at.w).contains(&at.x) && (0.0..at.h).contains(&at.y);
        if button == PointerButton::Middle && is_on {
            app.item_held(panel, id);
        }
    })
    .on_middle_press(move |app: &mut App, tx: &mut Tx| app.item_middle(panel, id, tx))
}

impl App {
    /// The button went down on an item: it is chosen now, so that a drag that follows takes it.
    pub fn item_down(&mut self, panel: Id, id: u32, tx: &mut Tx) {
        self.inspect.hands.leave();
        self.panels.focus(panel);
        tx.blur();
        self.item_held(panel, id);
        if self.settings.act_on_press {
            self.item_chosen(panel, id, tx.mods());
        }
    }

    /// A button is held on an item: what comes of it is about the file that it is now.
    fn item_held(&mut self, panel: Id, id: u32) {
        let path = self.tab_of(panel).and_then(|tab| tab.path_of(id));
        self.input.down = path.map(|path| Down { panel, id, path });
    }

    /// Whether one click opens the item `id`.
    fn opens_with_one(&self, panel: Id, id: u32) -> bool {
        let item = self.tab_of(panel).and_then(|tab| tab.item(id));
        let set = &self.settings;
        set.single_click
            && (!set.single_click_folders_only || item.is_some_and(|item| item.is_folder()))
    }

    /// The number that the item has now which had `id` when the button went down on it. Nothing when
    /// it is gone.
    fn still(&self, panel: Id, id: u32) -> Option<u32> {
        let is_it = |it: &&Down| (it.panel, it.id) == (panel, id);
        let Some((pressed, tab)) = self
            .input
            .down
            .as_ref()
            .filter(is_it)
            .zip(self.tab_of(panel))
        else {
            return Some(id);
        };
        if tab.path_of(id).is_some_and(|path| path == pressed.path) {
            return Some(id);
        }
        let found = tab.listing.find([pressed.path.as_path()]);
        found.first().copied()
    }

    /// Chooses the item `id` as a click with `mods` held does.
    fn item_chosen(&mut self, panel: Id, id: u32, mods: Mods) {
        let Some(tab) = self.tab_of_mut(panel) else {
            return;
        };
        let view = Arc::clone(&tab.view);
        if mods.shift {
            tab.choice.run_to(&view, id, mods.cmd);
        } else if mods.cmd {
            tab.choice.toggle(id);
        } else if !tab.choice.marks.has(id) {
            tab.choice.only(id);
        } else {
            // One of several: which of them stay is decided when the button comes up, since a
            // drag takes them all.
            tab.choice.cursor = Some(id);
        }
        self.choice_moved(panel);
    }

    /// The button came up on the item it went down on.
    pub fn item_pressed(&mut self, panel: Id, id: u32, tx: &mut Tx) {
        let mods = tx.mods();
        // A key and a screen reader press what is there, and nothing went down before.
        let id = if tx.press_clicks() == 0 {
            Some(id)
        } else {
            self.still(panel, id)
        };
        let Some(id) = id else { return };
        if !self.settings.act_on_press {
            self.item_chosen(panel, id, mods);
        }
        if mods.shift || mods.cmd {
            return;
        }
        let Some(tab) = self.tab_of_mut(panel) else {
            return;
        };
        tab.choice.only(id);
        let Some(path) = tab.path_of(id) else { return };
        let opens = self.opens_with_one(panel, id);
        // A key is no click.
        let clicks = tx.press_clicks();
        let count = if clicks == 0 {
            Some(Count::First)
        } else {
            self.input.clicks.count(&path, opens)
        };
        let is_meant = match count {
            Some(Count::First) => opens,
            // Rune tells of those that it counts as two itself.
            Some(Count::Second) => clicks == 1,
            Some(Count::Spent) => false,
            None => opens && clicks < 2,
        };
        if is_meant {
            self.item_activated(panel, id, tx);
        }
    }

    /// A click on the item at `path`, which is chosen once its list is read: whether it is the
    /// second of two there.
    pub fn is_second_ahead(&mut self, path: &Path) -> bool {
        matches!(self.input.clicks.count(path, false), Some(Count::Second))
    }

    /// An item was pressed twice, by the count of Rune or of the stack.
    pub fn item_opened(&mut self, panel: Id, id: u32, tx: &mut Tx) {
        let mods = tx.mods();
        if !mods.shift
            && !mods.cmd
            && !self.input.clicks.is_spent()
            && let Some(id) = self.still(panel, id)
            && !self.opens_with_one(panel, id)
        {
            self.item_activated(panel, id, tx);
        }
    }

    /// Opens an item, or answers with it when that is what the window is there for.
    pub(crate) fn item_activated(&mut self, panel: Id, id: u32, tx: &mut Tx) {
        if !self.pick_open(panel, id, tx) {
            self.open_items(panel, &[id], tx);
        }
    }

    /// An item was pressed with the wheel.
    fn item_middle(&mut self, panel: Id, id: u32, tx: &mut Tx) {
        let Some(id) = self.still(panel, id) else {
            return;
        };
        let Some(tab) = self.tab_of(panel) else {
            return;
        };
        let folder = tab.item(id).is_some_and(|item| item.is_folder());
        let Some(path) = tab.path_of(id) else { return };
        // Among items from many folders one asks where it is, and goes on through the list.
        if tab.flat
            && let Some(within) = path.parent()
        {
            self.new_tab(panel, Moment::at(within.to_path_buf(), path), false);
        } else if folder {
            self.open_aside(panel, path);
        } else {
            self.item_activated(panel, id, tx);
        }
    }

    /// Opens a folder where a press with the wheel does.
    pub fn open_aside(&mut self, panel: Id, path: PathBuf) {
        let to = Moment::new(path);
        match self.settings.middle_click {
            MiddleClick::OpenInNewTab => self.new_tab(panel, to, false),
            MiddleClick::OpenInSplit => self.split(panel, to, Edge::Right),
        }
    }

    /// The menu of an item was asked for. It is about everything chosen when the item is part of
    /// that, else about the item.
    pub fn item_menu(&mut self, panel: Id, id: u32, tx: &mut Tx) {
        self.panels.focus(panel);
        let Some(tab) = self.tab_of_mut(panel) else {
            return;
        };
        if tab.choice.marks.has(id) {
            tab.choice.cursor = Some(id);
        } else {
            tab.choice.only(id);
        }
        self.menu_at(Some(id), tx);
    }

    /// A press beside the items.
    pub fn blank_pressed(&mut self, panel: Id, tx: &mut Tx) {
        let mods = tx.mods();
        self.panels.focus(panel);
        tx.blur();
        if !mods.shift
            && !mods.cmd
            && !self.is_banding()
            && let Some(tab) = self.tab_of_mut(panel)
        {
            tab.choice.clear();
        }
        if self.settings.dblclick_bg_parent && tx.press_clicks() == 2 {
            self.go_up(panel);
        }
    }

    /// What a drag that begins on the item `id` carries.
    fn carries(&self, panel: Id, id: u32) -> Option<Vec<PathBuf>> {
        let tab = self.tab_of(panel).filter(|tab| !tab.shows_drives())?;
        let paths = if tab.choice.marks.has(id) {
            tab.targets()
        } else {
            vec![tab.path_of(id)?]
        };
        (!paths.is_empty()).then_some(paths)
    }

    /// The same, and where they come from.
    pub fn carried(&self, panel: Id, id: u32) -> Option<Carried> {
        let tab = self.tab_of(panel).filter(|tab| !tab.is_gathered)?;
        let id = self.still(panel, id)?;
        Some(Carried {
            paths: self.carries(panel, id)?,
            is_real: tab.is_real(),
            is_folder: tab.item(id).is_some_and(|item| item.is_folder()),
        })
    }

    /// Whether the item is not quite there: it was cut and waits to be pasted, or it is a drive
    /// that is not mounted. That one says so in words, which have to be read where the strongest
    /// contrast is wanted.
    pub fn is_cut(&self, tab: &Tab, id: u32) -> bool {
        !self.look.colors.strong && self.is_away(tab, id)
            || !self.underway.cut.is_empty()
                && tab
                    .path_of(id)
                    .is_some_and(|path| self.underway.cut.contains(&path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the second of two clicks, `apart` from the first, does nothing when that opened
    /// something.
    fn is_one_thing(apart: [f32; 2], after: f64, finger: bool) -> bool {
        let mut clicks = Clicks::default();
        clicks.down((1.0, [50.0, 50.0]), 0.5, finger);
        assert!(matches!(
            clicks.count(Path::new("/a"), true),
            Some(Count::First)
        ));
        let place = [50.0 + apart[0], 50.0 + apart[1]];
        clicks.down((1.0 + after, place), 0.5, finger);
        clicks.is_spent()
    }

    #[test]
    fn a_finger_comes_down_further_off_than_the_mouse() {
        for (apart, by_mouse, by_finger) in [
            ([0.0, 0.0], true, true),
            ([4.0, 4.0], true, true),
            ([5.0, 0.0], false, true),
            ([30.0, 20.0], false, true),
            ([0.0, 41.0], false, false),
        ] {
            assert_eq!(is_one_thing(apart, 0.3, false), by_mouse, "{apart:?}");
            assert_eq!(is_one_thing(apart, 0.3, true), by_finger, "{apart:?}");
            assert!(!is_one_thing(apart, 0.6, true), "{apart:?}");
        }
    }
}
