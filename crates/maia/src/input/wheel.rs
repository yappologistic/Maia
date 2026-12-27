//! The wheel over whatever takes it.

use rune::{Tx, WheelEvent};

use crate::app::App;

/// The wheel, once nothing under the pointer took it for itself. True when it goes the other way
/// round, and is handed to what scrolls there.
pub fn wheel(app: &mut App, event: WheelEvent, tx: &mut Tx) -> bool {
    if !app.settings.reverse_scroll {
        return false;
    }
    let below = tx
        .hover
        .as_ref()
        .and_then(|over| over.paths.first().cloned());
    let Some(below) = below else { return false };
    tx.forward_wheel_event_to(below, app.wheel_way(event));
    true
}

impl App {
    /// The wheel as it is meant: the other way round when that is set. What takes the wheel for
    /// itself asks here first.
    pub fn wheel_way(&self, event: WheelEvent) -> WheelEvent {
        if !self.settings.reverse_scroll {
            return event;
        }
        let mut turned = event;
        (turned.dx, turned.dy) = (-event.dx, -event.dy);
        turned.ticks = event.ticks.map(|ticks| -ticks);
        turned.ticks_x = event.ticks_x.map(|ticks| -ticks);
        turned.unrouted_dy = event.unrouted_dy.map(|way| -way);
        turned
    }
}
