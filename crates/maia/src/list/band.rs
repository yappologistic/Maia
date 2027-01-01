//! The rubber band: a drag over the list that chooses what it touches.

use std::path::PathBuf;

use maia_fs::listing::Listing;
use maia_fs::marks::Marks;
use maia_ui::Look;
use rune::{Drag, El, Phase, Tx};

use super::lay;
use crate::app::App;
use crate::panels::Id;
use crate::tab::Tab;

/// Points the pointer moves before it is a band and no press.
const SLACK: f32 = 4.0;
/// Points beside the list within which it moves by itself, and how fast at most, in points in a
/// second.
const REACH: f32 = 36.0;
const SPEED: f32 = 1400.0;

/// A band being drawn.
#[derive(Clone, Debug)]
pub struct Band {
    /// The panel it is in.
    pub panel: Id,
    /// Where it began, from the top left of everything listed.
    from: [f32; 2],
    /// Where the pointer is, from the top left of what is seen of it.
    at: [f32; 2],
    /// What was chosen before and stays so.
    before: Before,
    /// Whether it has begun: a press that barely moves is a press.
    begun: bool,
    /// Where the list is in the window.
    corner: [f32; 2],
}

/// What was chosen when a band began, in the folder as it was then.
#[derive(Clone, Debug)]
struct Before {
    listing: Listing,
    chosen: Marks,
    /// The same items as they are numbered in a later reading of the folder, and in which.
    now: Marks,
    reading: u64,
}

impl Before {
    fn new(tab: &Tab, chosen: Marks) -> Self {
        Self {
            listing: tab.listing.clone(),
            now: chosen.clone(),
            chosen,
            reading: tab.reads(),
        }
    }

    /// Those of them that `tab` lists now.
    fn in_tab(&mut self, tab: &Tab) -> Marks {
        if self.reading != tab.reads() {
            let paths: Vec<_> = self
                .chosen
                .iter()
                .filter_map(|id| self.listing.path(id))
                .collect();
            let found = tab.listing.find(paths.iter().map(PathBuf::as_path));
            (self.now, self.reading) = (found.into_iter().collect(), tab.reads());
        }
        self.now.clone()
    }
}

impl Band {
    /// The band over everything listed: left, top, right, bottom.
    fn reach(&self, scroll: [f32; 2]) -> [f32; 4] {
        let to = [self.at[0] + scroll[0], self.at[1] + scroll[1]];
        [
            self.from[0].min(to[0]),
            self.from[1].min(to[1]),
            self.from[0].max(to[0]),
            self.from[1].max(to[1]),
        ]
    }

    /// How it is drawn over the list of `tab`.
    pub fn draw(&self, look: &Look, tab: &Tab) -> El {
        if !self.begun {
            return rune::el();
        }
        let scroll = scroll_of(tab, look);
        let [left, top, right, bottom] = self.reach(scroll);
        let c = &look.colors;
        rune::el()
            .key("band")
            .pin(Some(left - scroll[0]), Some(top - scroll[1]), None, None)
            .size(right - left, bottom - top)
            .radius(look.corner(3.0))
            .fill(c.accent.alpha(0.14))
            .border(1.0, c.accent.alpha(0.6))
            .inert()
    }

    /// How fast the list moves by itself, in points in a second, for a pointer at `at` in a list
    /// `long` points long.
    fn pull(at: f32, long: f32) -> f32 {
        let past = if at < REACH {
            at - REACH
        } else if at > long - REACH {
            at - (long - REACH)
        } else {
            0.0
        };
        (past / REACH).clamp(-2.0, 2.0) * SPEED * 0.5
    }
}

fn scroll_of(tab: &Tab, look: &Look) -> [f32; 2] {
    if lay(tab, look, [1.0, 1.0]).along {
        [tab.scroll, 0.0]
    } else {
        [-tab.across.get()[0], tab.scroll]
    }
}

/// `el` in the list of `panel`, where a drag draws a band.
pub fn starts(el: El, panel: Id) -> El {
    el.on_drag(
        move |app: &mut App, drag: &mut Drag, tx: &mut Tx| match drag.phase {
            Phase::Down => app.band_down(panel, drag.window_point(), tx),
            Phase::Move => app.band_moved(drag.window_point(), drag.dx.hypot(drag.dy), tx),
            Phase::Up => app.band_up(drag.cancelled()),
        },
    )
}

impl App {
    fn band_down(&mut self, panel: Id, pointer: [f32; 2], tx: &mut Tx) {
        // The keys that follow are meant for what the band chose.
        self.panels.focus(panel);
        self.underway.band_in = Some(panel);
        let Some(tab) = self.tab_of(panel) else {
            return;
        };
        let (key, mods) = (super::key(tab), tx.mods());
        tx.read_layout(key, move |app: &mut Self, rect, _| {
            let (Some([x, y, ..]), Some(tab)) = (rect, app.tab_of(panel)) else {
                return;
            };
            // After a quick tap the button is up by now.
            if !app.has_band(panel) {
                return;
            }
            let scroll = scroll_of(tab, &app.look);
            let at = [pointer[0] - x, pointer[1] - y];
            let chosen = if mods.cmd || mods.shift {
                tab.choice.marks.clone()
            } else {
                Marks::new()
            };
            app.underway.band = Some(Band {
                panel,
                from: [at[0] + scroll[0], at[1] + scroll[1]],
                at,
                before: Before::new(tab, chosen),
                begun: false,
                corner: [x, y],
            });
        });
    }

    fn band_moved(&mut self, pointer: [f32; 2], far: f32, tx: &mut Tx) {
        let Some(band) = &mut self.underway.band else {
            return;
        };
        band.begun |= far >= SLACK;
        band.at = [pointer[0] - band.corner[0], pointer[1] - band.corner[1]];
        self.band_choose();
        tx.instant();
    }

    /// Chooses what the band touches.
    fn band_choose(&mut self) {
        let Some(band) = self.underway.band.as_mut().filter(|band| band.begun) else {
            return;
        };
        let Some(panel) = self.panels.get_mut(band.panel) else {
            return;
        };
        let (room, under) = (panel.room, panel.under(&self.look));
        let tab = panel.tab_mut();
        if tab.listing.root() != band.before.listing.root() {
            // It was drawn over other files.
            self.underway.band = None;
            return;
        }
        let laid = lay(tab, &self.look, room);
        let [left, top, right, bottom] = band.reach(scroll_of(tab, &self.look));
        let [above, before] = [laid.inset[0] + under, laid.inset[1]];
        let (across, down) = if laid.along {
            (
                [top - above, bottom - above],
                [left - before, right - before],
            )
        } else {
            (
                [left - before, right - before],
                [top - above, bottom - above],
            )
        };
        // A band that is not as far in as that lies between items, and is made smaller for it.
        let [beside, around] = laid.free;
        let across = [across[0] + beside, across[1] - beside];
        let down = [down[0] + around, down[1] - around];
        let touched = laid.flow.touched(across, down.map(f64::from));
        tab.choice.choose(band.before.in_tab(tab));
        let view = std::sync::Arc::clone(&tab.view);
        for places in touched {
            tab.choice.add(&view, places);
        }
        tab.choice.cursor = None;
    }

    fn band_up(&mut self, cancelled: bool) {
        self.underway.band_in = None;
        let Some(mut band) = self.underway.band.take() else {
            return;
        };
        let Some(tab) = self.tab_of_mut(band.panel) else {
            return;
        };
        if cancelled && band.begun {
            tab.choice.choose(band.before.in_tab(tab));
        }
    }

    /// Whether the button is down in the list of `panel` where a band can begin. It chose the row
    /// it is on, which does not take the drag over then.
    pub fn has_band(&self, panel: Id) -> bool {
        self.underway.band_in == Some(panel)
    }

    /// Whether a band is being drawn, not only begun.
    pub fn is_banding(&self) -> bool {
        self.underway.band.as_ref().is_some_and(|band| band.begun)
    }

    /// Moves the list under a band whose pointer is at its edge. True when it did.
    pub fn poll_band(&mut self, seconds: f32, tx: &mut Tx) -> bool {
        let Some(band) = self.underway.band.as_ref().filter(|band| band.begun) else {
            return false;
        };
        let Some(panel) = self.panels.get(band.panel) else {
            return false;
        };
        let (tab, room) = (panel.tab(), panel.room);
        let laid = lay(tab, &self.look, room);
        let ([x, y], [wide, high]) = (band.at, room);
        let (at, room) = if laid.along { (x, wide) } else { (y, high) };
        let under = panel.under(&self.look);
        let pull = Band::pull(at - under, room - under);
        if pull == 0.0 {
            return false;
        }
        let most = (laid.flow.height() as f32 + laid.inset[0] * 2.0 + under - room).max(0.0);
        let to = (tab.scroll + pull * seconds).clamp(0.0, most);
        if to.total_cmp(&tab.scroll).is_eq() {
            return false;
        }
        let (key, id) = (super::key(tab), band.panel);
        if laid.along {
            tx.scroll_to_instant(key, to, 0.0);
        } else {
            tx.scroll_to_instant(key, -tab.across.get()[0], to);
        }
        if let Some(tab) = self.tab_of_mut(id) {
            tab.scroll = to;
        }
        self.band_choose();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_moves_faster_the_further_the_pointer_is_past_its_edge() {
        assert_eq!(Band::pull(200.0, 400.0), 0.0);
        assert!(Band::pull(20.0, 400.0) < 0.0);
        assert!(Band::pull(-20.0, 400.0) < Band::pull(20.0, 400.0));
        assert!(Band::pull(390.0, 400.0) > 0.0);
        assert_eq!(Band::pull(9_000.0, 400.0), SPEED);
    }
}
