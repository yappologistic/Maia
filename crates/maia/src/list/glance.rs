//! Lists that move by themselves: to where the keyboard is, or to where they were.

use rune::Tx;

use super::{Laid, item_key, key, lay};
use crate::app::App;
use crate::tab::{Glance, Tab};

/// Moves the viewport `list`, which shows `tab` as it is `laid`, just so far that the item `id` with the
/// key `item` is seen, and is not under the toolbar over its first `under` points.
pub fn bring(
    tx: &mut Tx,
    [list, item]: [String; 2],
    (tab, laid): (&Tab, &Laid),
    id: u32,
    (high, under): (f32, f32),
) {
    let place = tab.view.place(id).filter(|_| under > 0.0 && high > under);
    let Some(span) = place.and_then(|place| laid.flow.span(place)) else {
        tx.scroll_into_view_in(list, item);
        return;
    };
    if let Some(far) = far_enough(tab.scroll, span, laid.inset[0], high - under) {
        tx.scroll_to_instant(list, 0.0, far);
    }
}

/// Where a list that is `now` so far down goes for what begins and ends at `span` to be in the
/// `seen` points of it, with `above` left at both sides. None when it is there.
fn far_enough(now: f32, [from, to]: [f64; 2], above: f32, seen: f32) -> Option<f32> {
    let highest = from as f32;
    let lowest = to as f32 + 2.0 * above - seen;
    // One that is higher than the list begins where that does.
    if now > highest || lowest > highest {
        (now.total_cmp(&highest).is_ne()).then_some(highest)
    } else {
        (now < lowest).then_some(lowest)
    }
}

impl App {
    /// Lists go where they are to go, once what is there is drawn.
    pub fn poll_glances(&mut self, tx: &mut Tx) {
        let look = std::rc::Rc::clone(&self.look);
        for panel in self.panels.iter_mut() {
            let (room, under) = (panel.room, panel.under(&look));
            let tab = panel.tab_mut();
            if tab.view.items.is_empty() {
                continue;
            }
            let far = match tab.glance.take() {
                // The list it is a place in is still being worked out.
                waits @ Some(Glance::Ordered | Glance::Under(_)) if !tab.is_ordered() => {
                    tab.glance = waits;
                    continue;
                }
                Some(Glance::Cursor | Glance::Ordered) => {
                    if let Some(id) = tab.choice.cursor {
                        let laid = lay(tab, &look, room);
                        let keys = [key(tab), item_key(tab, id)];
                        bring(tx, keys, (tab, &laid), id, (room[1], under));
                    }
                    continue;
                }
                Some(Glance::To(far)) => far,
                Some(Glance::Under(spot)) => {
                    let Some(far) = spot.scroll(tab, &look) else {
                        continue;
                    };
                    far
                }
                None => continue,
            };
            if lay(tab, &look, room).along {
                tx.scroll_to_instant(key(tab), far, 0.0);
            } else {
                tx.scroll_to_instant(key(tab), -tab.across.get()[0], far);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_goes_no_further_than_it_has_to() {
        let to = |now, span| far_enough(now, span, 8.0, 400.0);
        assert_eq!(to(0.0, [0.0, 100.0]), None, "it is seen");
        assert_eq!(to(300.0, [100.0, 200.0]), Some(100.0), "it is above");
        assert_eq!(to(0.0, [500.0, 600.0]), Some(216.0), "it is below");
        assert_eq!(to(216.0, [500.0, 600.0]), None, "it is there now");
        assert_eq!(to(0.0, [500.0, 1000.0]), Some(500.0), "it has no room");
    }
}
