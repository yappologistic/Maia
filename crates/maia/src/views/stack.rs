//! One item at a time, large, with those beside it standing next to it on the same floor, and a
//! rail below that leads through all of them.

mod draw;
mod runs;

use maia_fs::view::View;
use rune::{GesturePhase, Tx, WheelEvent};

pub use draw::stack;
pub use runs::Runs;

use crate::app::App;
use crate::panels::Id;
use crate::tab::{Reach, Step, Tab};

/// How many items Page Up and Page Down pass.
pub const PAGE: isize = 10;
/// How far fingers go on a touchpad for one item, in points.
const FINGER: f32 = 48.0;
/// Items on one side of the middle that are drawn at most: the row is faded out before.
const BESIDE: usize = 7;

/// Above the row, between it and the name, the name with the line below it, and the rail with its
/// words.
const ABOVE: f32 = 24.0;
const BELOW: f32 = 20.0;
const TITLE: f32 = 48.0;
const RAIL: f32 = 60.0;

/// What the stacks remember besides what is chosen.
#[derive(Default)]
pub struct Stacks {
    /// How far fingers went since the last item, in points.
    turned: f32,
    /// The place on the rail of a tab that is pointed at.
    peek: Option<(u64, usize)>,
    /// Where runs of the order begin, of the list that was drawn last.
    runs: Runs,
}

/// The place that stands in the middle.
fn middle(tab: &Tab) -> usize {
    let view: &View = &tab.view;
    let at = tab.choice.cursor.and_then(|id| view.place(id));
    at.unwrap_or(0)
}

/// How large the item in the middle is in `room`.
pub fn side(room: [f32; 2]) -> f32 {
    let high = room[1] - ABOVE - BELOW - TITLE - RAIL;
    high.min(room[0] * 0.42).clamp(48.0, 460.0).round()
}

impl App {
    /// Tells what stands in the stack of the panel `id`, so that its pictures are made.
    pub fn stack_seen(&mut self, id: Id) {
        let Some(tab) = self.tab_of(id).filter(|tab| tab.settings.stack_view) else {
            return;
        };
        let (at, count, number) = (middle(tab), tab.view.items.len(), tab.id);
        let seen = at.saturating_sub(BESIDE)..(at + BESIDE + 1).min(count);
        self.list_seen(id, number, seen);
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
        *turned = 0.0;
        self.stack_step(id, by);
        true
    }

    /// The pointer is over the rail of the tab `number`, `share` of the way along it.
    fn rail_pointed(&mut self, id: Id, share: Option<f32>, tx: &mut Tx) {
        let peek = self.tab_of(id).and_then(|tab| {
            let place = place_at(share?, tab.view.items.len())?;
            Some((tab.id, place))
        });
        if peek == self.views.stacks.peek {
            tx.live_only();
        }
        self.views.stacks.peek = peek;
    }

    /// The rail was taken hold of at `share` of the way along it.
    fn rail_taken(&mut self, id: Id, share: f32) {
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
    reason = "a share between 0 and 1 of a list, to the nearest point of a rail"
)]
fn place_at(share: f32, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(((f64::from(share.clamp(0.0, 1.0)) * last as f64).round() as usize).min(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_of_the_rail_are_the_first_and_the_last() {
        assert_eq!(place_at(0.0, 0), None);
        assert_eq!(place_at(0.5, 1), Some(0));
        assert_eq!(place_at(-1.0, 9), Some(0));
        assert_eq!(place_at(2.0, 9), Some(8));
        assert_eq!(place_at(0.5, 9), Some(4));
        assert_eq!(place_at(f32::NAN, 9), Some(0));
    }

    #[test]
    fn the_picture_leaves_room_for_its_name_and_the_rail() {
        assert_eq!(side([900.0, 600.0]), 378.0);
        assert_eq!(side([900.0, 400.0]), 248.0);
        assert_eq!(side([100.0, 100.0]), 48.0);
    }
}
