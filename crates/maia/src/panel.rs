//! A panel: tabs, one of which is in front, and what is open beside its list.

use std::cell::Cell;

use crate::chrome::{Held, Kinds, Revealed};
use crate::list::{Mode, Ribbon, Spot};
use crate::notches::Notches;
use crate::panels::Id;
use crate::tab::Tab;
use maia_ui::Look;

/// A panel of the window.
pub struct Panel {
    /// Its own number in the window.
    pub id: Id,
    /// Whether its inspector is open.
    pub inspector: bool,
    /// How wide it was last drawn, in points.
    pub wide: f32,
    /// The size of its list as it was last drawn, in points.
    pub room: [f32; 2],
    /// Turns of the wheel over its list with Ctrl held.
    pub notches: Notches,
    /// What was under the pointer when they began, and when the last one was.
    pub zoomed: Option<(Spot, f64)>,
    /// What kinds of things its list is made of.
    pub kinds: Kinds,
    /// The years beside its bar.
    pub ribbon: Ribbon,
    /// How wide its tabs stay while the pointer closes some.
    pub held: Option<Held>,
    /// The tab under the pointer, where the style has to know: no line stands beside it.
    pub pointed: Option<u64>,
    /// The tab that the strip was last scrolled to.
    pub revealed: Option<Revealed>,
    /// Whether the toolbar of the macOS style had room for the menu of views as it was last drawn.
    pub shows_views: Cell<bool>,
    tabs: Vec<Tab>,
    front: usize,
}

impl Panel {
    /// A panel with one tab.
    pub fn new(id: Id, tab: Tab) -> Self {
        Self {
            id,
            inspector: false,
            wide: 0.0,
            room: [0.0; 2],
            notches: Notches::default(),
            zoomed: None,
            kinds: Kinds::default(),
            ribbon: Ribbon::default(),
            held: None,
            pointed: None,
            revealed: None,
            shows_views: Cell::new(false),
            tabs: vec![tab],
            front: 0,
        }
    }

    /// How much of its list lies under the toolbar, in points. In the style of macOS pictures and
    /// columns go on beneath it, as in Finder. A list with titles ends at them.
    pub fn under(&self, look: &Look) -> f32 {
        let tab = self.tab();
        let goes_on = look.is_mac()
            && !tab.hides_list()
            && matches!(tab.mode(), Mode::Tiles(_) | Mode::Columns);
        if goes_on {
            crate::chrome::mac_head_high(self)
        } else {
            0.0
        }
    }

    /// Its tabs from the left.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Its tabs, to change them.
    pub fn tabs_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    /// The place of the tab in front.
    pub fn front(&self) -> usize {
        self.front
    }

    /// The tab in front.
    #[expect(clippy::expect_used, reason = "the last tab is never taken away")]
    pub fn tab(&self) -> &Tab {
        self.tabs
            .get(self.front)
            .or(self.tabs.first())
            .expect("a panel has a tab")
    }

    /// The tab in front, to change it.
    #[expect(clippy::expect_used, reason = "the last tab is never taken away")]
    pub fn tab_mut(&mut self) -> &mut Tab {
        let at = self.front.min(self.tabs.len().saturating_sub(1));
        self.tabs.get_mut(at).expect("a panel has a tab")
    }

    /// Brings the tab at `at` to the front.
    pub fn show(&mut self, at: usize) {
        if at < self.tabs.len() {
            self.front = at;
        }
    }

    /// Brings the tab `by` places on to the front, round the end.
    pub fn turn(&mut self, by: isize) {
        let count = self.tabs.len().cast_signed();
        self.front = (self.front.cast_signed() + by)
            .rem_euclid(count)
            .cast_unsigned();
    }

    /// Puts `tab` at the place `at`, or after the one in front. Pinned tabs stay at the left.
    pub fn insert(&mut self, tab: Tab, at: Option<usize>, show: bool) -> usize {
        let pins = self.tabs.iter().filter(|tab| tab.pinned).count();
        let (least, most) = if tab.pinned {
            (0, pins)
        } else {
            (pins, self.tabs.len())
        };
        let at = at.unwrap_or(self.front + 1).clamp(least, most);
        self.tabs.insert(at, tab);
        if show {
            self.front = at;
        } else if at <= self.front {
            self.front += 1;
        }
        at
    }

    /// Takes the tab at `at` out, unless it is the only one. The one after it comes to the front.
    pub fn take(&mut self, at: usize) -> Option<Tab> {
        if self.tabs.len() < 2 || at >= self.tabs.len() {
            return None;
        }
        let tab = self.tabs.remove(at);
        if at < self.front || self.front == self.tabs.len() {
            self.front -= 1;
        }
        Some(tab)
    }

    /// The tab in front of a panel that is gone.
    pub fn into_tab(mut self) -> Option<Tab> {
        (self.front < self.tabs.len()).then(|| self.tabs.remove(self.front))
    }

    /// The tabs of a panel that is gone.
    pub fn into_tabs(self) -> Vec<Tab> {
        self.tabs
    }

    /// Moves the tab at `from` to the place `to`, or as near to it as pins let it.
    pub fn shift(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let front = self.tab().id;
        let pins = self.tabs.iter().filter(|tab| tab.pinned).count();
        let tab = self.tabs.remove(from);
        let to = if tab.pinned {
            to.min(pins - 1)
        } else {
            to.clamp(pins, self.tabs.len())
        };
        self.tabs.insert(to, tab);
        self.front = self
            .tabs
            .iter()
            .position(|tab| tab.id == front)
            .unwrap_or(0);
    }

    /// Pins the tab at `at`, or lets it go. It moves to where it belongs.
    pub fn pin(&mut self, at: usize) {
        let Some(tab) = self.tabs.get_mut(at) else {
            return;
        };
        tab.pinned = !tab.pinned;
        let front = self.tab().id;
        self.tabs.sort_by_key(|tab| !tab.pinned);
        self.front = self
            .tabs
            .iter()
            .position(|tab| tab.id == front)
            .unwrap_or(0);
    }

    /// A panel for tests of what does not look into it.
    #[cfg(test)]
    pub fn empty(id: Id) -> Self {
        Self::new(id, tests::tab(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_base::Wake;
    use maia_fs::look::ViewSettings;
    use std::sync::Arc;

    pub(super) fn tab(id: u64) -> Tab {
        Tab::new(
            id,
            ViewSettings::default(),
            &Wake::none(),
            Arc::new(|_| None),
        )
    }

    /// Tabs 0, 1 and so on, `pins` of them pinned.
    fn panel(count: u64, pins: usize, front: usize) -> Panel {
        let mut panel = Panel::new(1, tab(0));
        panel.tabs.extend((1..count).map(tab));
        for tab in panel.tabs.iter_mut().take(pins) {
            tab.pinned = true;
        }
        panel.front = front;
        panel
    }

    fn order(panel: &Panel) -> (Vec<u64>, u64) {
        (
            panel.tabs.iter().map(|tab| tab.id).collect(),
            panel.tab().id,
        )
    }

    #[test]
    fn a_new_tab_comes_after_the_one_in_front_and_after_pins() {
        let mut panel = panel(3, 1, 0);
        assert_eq!(panel.insert(tab(7), None, true), 1);
        assert_eq!(order(&panel), (vec![0, 7, 1, 2], 7));
        assert_eq!(panel.insert(tab(8), Some(0), false), 1);
        assert_eq!(order(&panel), (vec![0, 8, 7, 1, 2], 7));
        panel.insert(tab(9), Some(99), false);
        assert_eq!(order(&panel), (vec![0, 8, 7, 1, 2, 9], 7));
    }

    #[test]
    fn closing_brings_the_next_one_to_the_front() {
        let mut three = panel(3, 0, 1);
        assert_eq!(three.take(1).map(|tab| tab.id), Some(1));
        assert_eq!(order(&three), (vec![0, 2], 2));
        three.take(1);
        assert_eq!(order(&three), (vec![0], 0));
        assert!(three.take(0).is_none(), "a panel keeps its last tab");
        let mut three = panel(3, 0, 2);
        three.take(0);
        assert_eq!(order(&three), (vec![1, 2], 2));
        assert!(three.take(9).is_none());
    }

    #[test]
    fn tabs_move_and_turn_but_not_past_pins() {
        let mut panel = panel(4, 1, 2);
        panel.shift(2, 0);
        assert_eq!(order(&panel), (vec![0, 2, 1, 3], 2));
        panel.shift(0, 3);
        assert_eq!(order(&panel), (vec![0, 2, 1, 3], 2));
        panel.shift(1, 99);
        assert_eq!(order(&panel), (vec![0, 1, 3, 2], 2));
        panel.turn(1);
        assert_eq!(panel.tab().id, 0);
        panel.turn(-1);
        assert_eq!(panel.tab().id, 2);
        panel.show(42);
        assert_eq!(panel.tab().id, 2);
    }

    #[test]
    fn a_pinned_tab_goes_to_the_left_and_keeps_the_front() {
        let mut panel = panel(3, 0, 2);
        panel.pin(2);
        assert_eq!(order(&panel), (vec![2, 0, 1], 2));
        panel.pin(0);
        assert_eq!(order(&panel), (vec![2, 0, 1], 2));
        assert!(panel.tabs().iter().all(|tab| !tab.pinned));
    }
}
