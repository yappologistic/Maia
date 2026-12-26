//! Boxes to choose items by, one before each name and one for all in the titles.

use std::sync::Arc;

use maia_fs::listing::Item;
use maia_ui::{Look, check};
use rune::{Drag, El, Phase, Tx};

use super::lay;
use crate::app::App;
use crate::panels::Id;
use crate::tab::Tab;

/// The box, with the room after it.
const WIDE: f32 = 24.0;

/// The box that chooses everything, or nothing.
pub(super) fn for_all(look: &Look, tab: &Tab, panel: Id) -> El {
    let (chosen, count) = (tab.choice.marks.len(), tab.view.items.len());
    rune::row()
        .key("choose-all")
        .size(WIDE, 24.0)
        .items_center()
        .role("checkbox")
        .label("Select all")
        .checked(chosen == count && count > 0)
        .focusable(true)
        .focus_ring(2.0, 1.0, look.colors.accent)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(tab) = app.tab_of_mut(panel) {
                let view = Arc::clone(&tab.view);
                if chosen == count {
                    tab.choice.marks.clear();
                } else {
                    tab.choice.add(&view, 0..count);
                }
            }
        })
        .child(check(
            look,
            count > 0 && chosen == count,
            chosen > 0 && chosen < count,
        ))
}

/// The box of the item `id`. A drag from it goes over others, which become what it became.
pub fn of(look: &Look, tab: &Tab, panel: Id, id: u32, item: &Item<'_>, high: f32) -> El {
    let on = tab.choice.marks.has(id);
    rune::row()
        .key("box")
        .size(WIDE, high)
        .items_center()
        .role("checkbox")
        .label(format!("Select {}", item.text()))
        .checked(on)
        .focusable(true)
        // Space does the same for the item the keyboard is at; Tab goes past the list.
        .tab_index(-1)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // The pointer did it when its button went down.
            if tx.press_clicks() == 0 {
                app.box_turned(panel, id);
            }
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| match drag.phase {
            Phase::Down => {
                let on = app.box_turned(panel, id);
                drag.data = if on { 1.0 } else { 0.0 };
            }
            Phase::Move => app.boxes_painted(panel, id, drag.y, drag.data > 0.0),
            Phase::Up => {}
        })
        .child(check(look, on, false))
}

impl App {
    /// Chooses the item `id` too, or no longer. Whether it is chosen now.
    fn box_turned(&mut self, panel: Id, id: u32) -> bool {
        self.panels.focus(panel);
        let Some(tab) = self.tab_of_mut(panel) else {
            return false;
        };
        tab.choice.toggle(id);
        let on = tab.choice.marks.has(id);
        self.choice_moved(panel);
        on
    }

    /// Makes the boxes from that of `first` to the one `down` points below its top all `on`.
    fn boxes_painted(&mut self, panel: Id, first: u32, down: f32, on: bool) {
        let look = std::rc::Rc::clone(&self.look);
        let Some(panel) = self.panels.get_mut(panel) else {
            return;
        };
        let (id, room) = (panel.id, panel.room);
        let tab = panel.tab_mut();
        let laid = lay(tab, &look, room);
        let from = tab.view.place(first);
        let top = from.and_then(|from| laid.flow.span(from));
        let (Some(from), Some([top, _])) = (from, top) else {
            return;
        };
        let Some(to) = laid.flow.nearest(top + f64::from(down), 0.0) else {
            return;
        };
        let view = Arc::clone(&tab.view);
        let before = tab.choice.marks.len();
        let cursor = tab.choice.cursor;
        tab.choice.set(&view, from.min(to)..from.max(to) + 1, on);
        tab.choice.cursor = view.items.get(to).copied();
        if tab.choice.marks.len() != before || tab.choice.cursor != cursor {
            self.choice_moved(id);
        }
    }
}
