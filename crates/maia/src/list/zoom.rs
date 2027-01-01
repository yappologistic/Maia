//! Larger and smaller items with the wheel, around what is under the pointer.

use rune::WheelEvent;

use super::{Laid, Mode, cells, lay};
use crate::app::App;
use crate::panels::Id;
use crate::tab::{Glance, Tab};
use maia_ui::Look;

/// Seconds after which turning the wheel again is about what is under the pointer by then.
const ONE_TURN: f64 = 2.0;

/// A place in an item that stays under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The tab it is in, and the item.
    tab: u64,
    id: u32,
    /// How far in it, along the way the list moves, from 0 to 1.
    part: f32,
    /// Where the pointer is in the list with its titles.
    at: [f32; 2],
    /// How large that is.
    room: [f32; 2],
}

/// The height of what stands above the items.
pub(super) fn titles(tab: &Tab, look: &Look) -> f32 {
    if tab.mode().is_rows() {
        cells::head(look)
    } else {
        0.0
    }
}

/// `at`, a point in the list with its titles, along the way `laid` moves and across it.
fn turned(laid: &Laid, at: [f32; 2], above: f32) -> [f32; 2] {
    let [x, y] = [at[0], at[1] - above];
    if laid.along { [x, y] } else { [y, x] }
}

impl Spot {
    /// What is at the point `at` of the list of `tab`, whose items have `room`.
    fn under(tab: &Tab, look: &Look, room: [f32; 2], at: [f32; 2]) -> Option<Self> {
        let above = titles(tab, look);
        let laid = lay(tab, look, room);
        let [along, across] = turned(&laid, at, above);
        let down = f64::from(tab.scroll) + f64::from(along - laid.inset[0]);
        let place = laid.flow.nearest(down, across - laid.inset[1])?;
        let [from, to] = laid.flow.span(place)?;
        let part = ((down - from) / (to - from).max(1.0)).clamp(0.0, 1.0) as f32;
        Some(Self {
            tab: tab.id,
            id: tab.view.items.get(place).copied()?,
            part,
            at,
            room: [room[0], room[1] + above],
        })
    }

    /// How far `tab` has to go for the item to be there.
    pub(super) fn scroll(&self, tab: &Tab, look: &Look) -> Option<f32> {
        let above = titles(tab, look);
        let laid = lay(tab, look, [self.room[0], self.room[1] - above]);
        let [along, _] = turned(&laid, self.at, above);
        let [from, to] = laid.flow.span(tab.view.place(self.id)?)?;
        let down = from + (to - from) * f64::from(self.part);
        let far = (down + f64::from(laid.inset[0] - along)) as f32;
        Some(far.max(0.0))
    }
}

impl App {
    /// The wheel over the list of `id` with Ctrl held.
    pub(super) fn wheel_zooms(&mut self, id: Id, wheel: &WheelEvent) {
        let wheel = self.wheel_way(*wheel);
        let look = std::rc::Rc::clone(&self.look);
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        let steps = panel.notches.take(&wheel);
        // All that follows is about the list below the toolbar: with rows it begins there.
        let under = panel.under(&look);
        let [wide, high] = panel.room;
        let (room, zoomed) = ([wide, high - under], panel.zoomed.take());
        let tab = panel.tab_mut();
        if steps == 0 || !tab.mode().has_sizes() {
            return;
        }
        // Items beside each other move from line to line with the size. One is held on to while
        // the wheel turns, or the way back would lead elsewhere.
        let at = [wheel.x, wheel.y - under];
        let now = wheel.time.unwrap_or_default();
        let last = zoomed
            .filter(|(spot, then)| {
                spot.at.map(f32::to_bits) == at.map(f32::to_bits)
                    && spot.tab == tab.id
                    && now - then < ONE_TURN
            })
            .map(|(spot, _)| spot);
        let spot = last.or_else(|| Spot::under(tab, &look, room, at));
        let zoom = (0..steps.abs()).fold(tab.settings.zoom, |zoom, _| {
            Mode::zoom_step(zoom, steps > 0)
        });
        tab.set_zoom(zoom);
        tab.glance = spot.map(Glance::Under).or(tab.glance);
        panel.zoomed = spot.map(|spot| (spot, now));
    }
}
