//! The items of a folder standing in a row like cards in a box, seen from the front and a little
//! above. The one the keyboard is at is drawn out of the row, its name above it, and ticks below
//! lead through all of them.
//!
//! Faces are drawn flat to the screen and only the row recedes at an angle, so pictures, icons and
//! names stay crisp. Cards out of sight are not built, and nothing is drawn once the row stands.

mod card;
mod draw;
mod glow;
mod row;
mod runs;
mod ticks;
mod ways;

use std::ops::Range;

use rune::{GesturePhase, Tx, WheelEvent};

pub use draw::{PIXELS, stack};
pub use runs::Runs;
pub use ways::Ways;

use crate::app::App;
use crate::panels::Id;
use crate::tab::{Reach, Step, Tab};

/// How many items Page Up and Page Down pass.
pub const PAGE: isize = 10;
/// How far fingers go on a touchpad for one item, in points.
const FINGER: f32 = 48.0;
/// How far the pointer slips between two presses that belong together.
const SLIP: f32 = 5.0;

/// The last press of the button on a row.
#[derive(Default)]
enum Press {
    #[default]
    None,
    /// When and where it was.
    First(f64, [f32; 2]),
    /// It belongs to the one before.
    Second,
}

/// What the stacks remember besides what is chosen.
#[derive(Default)]
pub struct Stacks {
    /// How far fingers went since the last item, in points.
    turned: f32,
    /// The place among the ticks of a tab that is pointed at.
    peek: Option<(u64, usize)>,
    /// The item of a tab whose card is pointed at, and the place that was out then: once another
    /// is, the card may no longer be under the pointer.
    lifted: Option<(u64, u32, usize)>,
    press: Press,
    /// The light behind the card that is out.
    glow: glow::Glow,
    /// Where runs of the order begin, of the list that was drawn last.
    runs: Runs,
}

/// The place of the card that is out of the row.
pub fn middle(tab: &Tab) -> usize {
    let at = tab.choice.cursor.and_then(|id| tab.view.place(id));
    at.unwrap_or(0)
}

/// The places whose cards can be in sight when the one at `middle` is out.
fn near(middle: usize, count: usize) -> Range<usize> {
    middle.saturating_sub(row::BEFORE)..(middle + row::BEHIND + 1).min(count)
}

/// How large a card is in the panel `room`.
pub fn side(room: [f32; 2]) -> f32 {
    row::Row::new(draw::stage(room)).side
}

impl App {
    /// Tells what stands in the stack of the panel `id`, so that its pictures are made.
    pub fn stack_seen(&mut self, id: Id) {
        let Some(tab) = self.tab_of(id).filter(|tab| tab.settings.stack_view) else {
            return;
        };
        let seen = near(middle(tab), tab.view.items.len());
        self.list_seen(id, tab.id, seen);
        self.light_stack();
    }

    /// The stack of the panel `id` goes `by` items on.
    fn stack_step(&mut self, id: Id, by: isize) {
        if let Some(tab) = self.tab_of_mut(id) {
            tab.step(Step::By(by), Reach::One);
        }
        self.choice_moved(id);
    }

    /// The wheel over the stack: an item for each notch, or for some way of the fingers.
    fn stack_wheel(&mut self, id: Id, wheel: &WheelEvent, tx: &mut Tx) -> bool {
        if wheel.mods.ctrl {
            return false;
        }
        let far = |x: f32, y: f32| if x.abs() > y.abs() { x } else { y };
        let notches = wheel.ticks.or(wheel.ticks_x);
        if let Some(down) = notches {
            let by = far(wheel.ticks_x.unwrap_or(0.0), down);
            self.views.stacks.turned -= by * FINGER;
        } else {
            if wheel.phase == GesturePhase::Began {
                self.views.stacks.turned = 0.0;
            }
            self.views.stacks.turned -= far(wheel.dx, wheel.dy);
        }
        let turned = &mut self.views.stacks.turned;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a turn of the wheel is a few items"
        )]
        let by = (*turned / FINGER).trunc().clamp(-100.0, 100.0) as isize;
        if by == 0 {
            tx.live_only();
            return true;
        }
        *turned %= FINGER;
        self.stack_step(id, by);
        true
    }

    /// The pointer came to the card of an item, or left it.
    fn card_pointed(&mut self, panel: Id, item: u32, on: bool, tx: &mut Tx) {
        let Some(tab) = self.tab_of(panel) else {
            return;
        };
        let (tab, out) = (tab.id, middle(tab));
        let lifted = &mut self.views.stacks.lifted;
        if on {
            *lifted = Some((tab, item, out));
        } else if lifted.is_some_and(|last| (last.0, last.1) == (tab, item)) {
            *lifted = None;
        } else {
            tx.live_only();
        }
    }

    /// Whether the card of `item` stands a little out of the row, as it is pointed at.
    fn lifts(&self, tab: &Tab, item: u32) -> bool {
        let out = middle(tab);
        self.views.stacks.lifted == Some((tab.id, item, out)) && tab.view.place(item) != Some(out)
    }

    /// The button goes down at `at` of the row. The first of two presses may draw the card from
    /// under the pointer, and the second is for that one, wherever it falls.
    fn row_pressed(&mut self, at: [f32; 2], tx: &mut Tx) {
        let now = tx.clock();
        let last = match self.views.stacks.press {
            Press::First(then, [x, y]) if now - then <= tx.double_click_interval() => {
                (at[0] - x).hypot(at[1] - y) <= SLIP
            }
            _ => false,
        };
        self.views.stacks.press = if last {
            Press::Second
        } else {
            Press::First(now, at)
        };
        tx.live_only();
    }

    /// The button went down on a card.
    fn card_down(&mut self, panel: Id, item: u32, tx: &mut Tx) {
        if !matches!(self.views.stacks.press, Press::Second) {
            self.item_down(panel, item, tx);
        }
    }

    /// The button came up on the card of `item`, or beside them all.
    fn card_pressed(&mut self, panel: Id, item: Option<u32>, tx: &mut Tx) {
        let tab = self.tab_of(panel);
        let out = tab.filter(|tab| !tab.choice.marks.is_empty());
        let out = out.and_then(|tab| tab.choice.cursor);
        match (&self.views.stacks.press, out, item) {
            // Where the first was beside them as well, nothing is chosen any more.
            (Press::Second, Some(out), _) => self.item_opened(panel, out, tx),
            (_, _, Some(item)) => self.item_pressed(panel, item, tx),
            _ => self.blank_pressed(panel, tx),
        }
    }

    /// The pointer is over the ticks of the panel, `share` of the way along them.
    fn ticks_pointed(&mut self, id: Id, share: Option<f32>, tx: &mut Tx) {
        let peek = self.tab_of(id).and_then(|tab| {
            let place = place_at(share?, tab.view.items.len())?;
            Some((tab.id, place))
        });
        if peek == self.views.stacks.peek {
            tx.live_only();
        }
        self.views.stacks.peek = peek;
    }

    /// The pin was taken to `share` of the way along the ticks.
    fn pin_taken(&mut self, id: Id, share: f32) {
        let Some(tab) = self.tab_of_mut(id) else {
            return;
        };
        let place = place_at(share, tab.view.items.len());
        let item = place.and_then(|place| tab.view.items.get(place).copied());
        if let Some(item) = item.filter(|item| tab.choice.cursor != Some(*item)) {
            tab.choice.only(item);
            self.choice_moved(id);
        }
    }
}

/// The place of `count` that is `share` of the way along.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "a share between 0 and 1 of a list, to the nearest point on the screen"
)]
fn place_at(share: f32, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(((f64::from(share.clamp(0.0, 1.0)) * last as f64).round() as usize).min(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_of_the_ticks_are_the_first_and_the_last() {
        assert_eq!(place_at(0.0, 0), None);
        assert_eq!(place_at(0.5, 1), Some(0));
        assert_eq!(place_at(-1.0, 9), Some(0));
        assert_eq!(place_at(2.0, 9), Some(8));
        assert_eq!(place_at(0.5, 9), Some(4));
        assert_eq!(place_at(f32::NAN, 9), Some(0));
    }
}
