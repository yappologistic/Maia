//! Lists that move by themselves: to where the keyboard is, or to where they were.

use rune::Tx;

use super::{item_key, key, lay};
use crate::app::App;
use crate::tab::Glance;

impl App {
    /// Lists go where they are to go, once what is there is drawn.
    pub fn poll_glances(&mut self, tx: &mut Tx) {
        let look = std::rc::Rc::clone(&self.look);
        for panel in self.panels.iter_mut() {
            let room = panel.room;
            let tab = panel.tab_mut();
            if tab.view.items.is_empty() {
                continue;
            }
            let far = match tab.glance.take() {
                Some(Glance::Cursor) => {
                    if let Some(id) = tab.choice.cursor {
                        tx.scroll_into_view_in(key(tab), item_key(id));
                    }
                    continue;
                }
                Some(Glance::To(far)) => far,
                Some(Glance::Under(spot)) if tab.is_ordered() => {
                    let Some(far) = spot.scroll(tab, &look) else {
                        continue;
                    };
                    far
                }
                // The list it is a place in is still being worked out.
                waits @ Some(Glance::Under(_)) => {
                    tab.glance = waits;
                    continue;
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
