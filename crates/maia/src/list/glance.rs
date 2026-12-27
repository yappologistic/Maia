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
                // The list it is a place in is still being worked out.
                waits @ Some(Glance::Ordered | Glance::Under(_)) if !tab.is_ordered() => {
                    tab.glance = waits;
                    continue;
                }
                Some(Glance::Cursor | Glance::Ordered) => {
                    if let Some(id) = tab.choice.cursor {
                        let list = key(tab);
                        let item = item_key(&list, id);
                        tx.scroll_into_view_in(list, item);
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
