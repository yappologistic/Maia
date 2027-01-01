//! Boxes to choose items by. The one of an item takes the place of its sign, or in the manner of
//! Windows stands before it: where the pointer is, and on what is chosen as long as that is more
//! than one.

use std::sync::Arc;

use maia_fs::listing::Item;
use maia_fs::marks::Marks;
use maia_ui::check_in_line;
use rune::{Drag, El, Phase, Tx};

use super::details::{arrow_room, level};
use super::named::APART;
use super::{Mode, ROW, lay};
use crate::app::App;
use crate::manner;
use crate::panels::Id;
use crate::tab::Tab;

/// How far a box can be hit around the place of a sign in a row.
const AROUND: f32 = 4.0;
/// How wide a box is that has a room of its own.
const BOX: f32 = 15.0;
/// How far the signs go to the side for a box before them, as it is seen.
pub(super) const ASIDE: f32 = 26.0;
/// The room of a box at the corner of a tile, which it is hit in too.
const CORNER: f32 = 28.0;

/// Whether the items of `tab` have boxes. Nothing is done to several drives at once.
pub(super) fn has(app: &App, tab: &Tab) -> bool {
    manner::has_boxes(&app.settings) && !tab.shows_drives()
}

/// The room before the signs of the lines of `tab` for their boxes. In the manner of Windows a box
/// stands there and the sign stays, and else in the place of the sign, as it does among columns:
/// the ones beside have no boxes, and all of them begin alike.
pub(super) fn room(app: &App, tab: &Tab) -> f32 {
    if app.look.is_windows() && has(app, tab) && tab.mode() != Mode::Columns {
        app.look.seen(ASIDE)
    } else {
        0.0
    }
}

/// `el` seen while the pointer is on the item it belongs to, and always when it `stays`.
fn appears(el: El, stays: bool) -> El {
    if stays {
        el
    } else {
        el.group_opacity(0.0, 1.0)
    }
}

/// The box that chooses everything, or nothing, over the signs of the rows. `None` when there are
/// no boxes.
pub(super) fn for_all(app: &App, tab: &Tab, panel: Id) -> Option<El> {
    let look = &app.look;
    let (chosen, count) = (tab.choice.marks.len(), tab.view.items.len());
    let choose = move |app: &mut App, _: &mut Tx| {
        if let Some(tab) = app.tab_of_mut(panel) {
            if chosen == count {
                tab.choice.choose(Marks::new());
            } else {
                tab.choose_all();
            }
        }
    };
    let every = chosen == count && count > 0;
    has(app, tab).then(|| {
        let side = ROW + AROUND * 2.0;
        // In the room of its own the box of a line is at the left of it.
        let left = if room(app, tab) > 0.0 {
            (BOX - ROW) / 2.0 - AROUND
        } else {
            -AROUND
        };
        let el = rune::row()
            .key("choose-all")
            .pin(Some(left), Some(-AROUND), None, None)
            .size(side, side)
            .center()
            .role("checkbox")
            .label("Select all")
            .checked(every)
            .focusable(true)
            .focus_ring(2.0, 1.0, look.ring())
            .on_press(choose)
            .child(check_in_line(look, every, chosen > 0 && !every));
        appears(el, chosen > 1)
    })
}

/// The box of the item `id` in a room `wide` and `high`, which is where the item begins. A drag
/// from it goes over others, which become what it became, or carries the item.
fn of(app: &App, tab: &Tab, panel: Id, (id, item): (u32, &Item<'_>), [wide, high]: [f32; 2]) -> El {
    let on = tab.choice.marks.has(id);
    let el = rune::row()
        .key("box")
        .size(wide, high)
        .center()
        .role("checkbox")
        .label(format!("Select {}", item.text()))
        .checked(on)
        .focusable(true)
        // Space does the same for the item the keyboard is at; Tab goes past the list.
        .tab_index(-1)
        // Pressing it twice turns it twice, and opens nothing.
        .on_double_press(|_: &mut App, _: &mut Tx| {})
        .child(check_in_line(&app.look, on, false));
    if app.input.carries_by_box {
        // It is turned once the button is up again: until then it may be a drag.
        let el = el.on_press(move |app: &mut App, _: &mut Tx| {
            app.box_turned(panel, id);
        });
        return crate::files::carries(el, panel, id);
    }
    el.on_press(move |app: &mut App, tx: &mut Tx| {
        // The pointer did it when its button went down.
        if tx.press_clicks() == 0 {
            app.box_turned(panel, id);
        }
    })
    .on_drag(
        move |app: &mut App, drag: &mut Drag, _: &mut Tx| match drag.phase {
            Phase::Down => {
                let on = app.box_turned(panel, id);
                let path = app.tab_of(panel).and_then(|tab| tab.path_of(id));
                app.underway.ticking = path.map(|path| (path, on));
            }
            Phase::Move => app.boxes_ticked(panel, id, [drag.x, drag.y]),
            Phase::Up => app.underway.ticking = None,
        },
    )
}

/// Whether the box of the item `id` is there without the pointer.
fn stays(tab: &Tab, id: u32) -> bool {
    tab.choice.marks.len() > 1 && tab.choice.marks.has(id)
}

/// Whether the item `id` has a ticked box beside its name, also without the pointer.
pub(super) fn is_ticked(app: &App, tab: &Tab, id: u32) -> bool {
    has(app, tab) && stays(tab, id)
}

/// The box of the item `id` for the beginning of a row that is `high` points high and the group that
/// hovers: over its `sign`, or before it in a [`room`] that is always there, so that nothing moves.
/// The sign comes back then, for what goes on with it.
pub(super) fn with_sign(
    app: &App,
    panel: Id,
    tab: &Tab,
    (id, item): (u32, &Item<'_>),
    sign: El,
    high: f32,
) -> (El, Option<El>) {
    let (look, stays) = (&app.look, stays(tab, id));
    let mark = of(app, tab, panel, (id, item), [ROW + AROUND * 2.0, high]);
    let room = room(app, tab);
    if room > 0.0 {
        let left = (BOX - ROW) / 2.0 - AROUND;
        // In a tree they are below each other all the same, before the arrows.
        let (left, room) = if tab.is_tree() {
            let before = f32::from(item.depth()) * level(look) + arrow_room(look);
            (left - room - before, 0.0)
        } else {
            (left, room)
        };
        let mark = mark.pin(Some(left), Some(0.0), None, None);
        let mark = rune::el().size(room, high).child(appears(mark, stays));
        return (mark, Some(sign));
    }
    let mark = mark.pin(Some(-AROUND), Some(0.0), None, None);
    let mark = rune::row()
        .size(ROW + APART, high)
        .items_center()
        .children((!stays).then(|| sign.group_opacity(1.0, 0.0)))
        .child(appears(mark, stays));
    (mark, None)
}

/// The box of the item `id` for the upper left corner of its tile.
pub(super) fn at_corner(app: &App, panel: Id, tab: &Tab, id: u32, item: &Item<'_>) -> Option<El> {
    has(app, tab).then(|| {
        let room = [CORNER, CORNER];
        let mark = of(app, tab, panel, (id, item), room);
        let mark = mark.pin(Some(0.0), Some(0.0), None, None);
        appears(mark, stays(tab, id))
    })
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

    /// Makes the boxes from the one that was pressed to the one `x` points right of the corner of
    /// the item `under` and `y` below it all the same, or among tiles, where a hand goes across
    /// lines, that one alone. The one that was pressed has another number than `under` once the
    /// folder was read again.
    fn boxes_ticked(&mut self, panel: Id, under: u32, [x, y]: [f32; 2]) {
        let look = std::rc::Rc::clone(&self.look);
        let Some(panel) = self.panels.get_mut(panel) else {
            return;
        };
        let (id, room) = (panel.id, panel.room);
        let tab = panel.tab_mut();
        let laid = lay(tab, &look, room);
        let Some((pressed, on)) = &self.underway.ticking else {
            return;
        };
        let first = if tab.path_of(under).as_ref() == Some(pressed) {
            Some(under)
        } else {
            tab.listing.find([pressed.as_path()]).first().copied()
        };
        let from = first.and_then(|first| tab.view.place(first));
        let corner = tab.view.place(under).and_then(|at| laid.flow.corner(at));
        let (Some(from), Some((top, left))) = (from, corner) else {
            return;
        };
        let [down, across] = if laid.along { [x, y] } else { [y, x] };
        let Some(to) = laid.flow.nearest(top + f64::from(down), left + across) else {
            return;
        };
        let view = Arc::clone(&tab.view);
        let before = tab.choice.marks.len();
        let cursor = tab.choice.cursor;
        let from = if matches!(tab.mode(), Mode::Tiles(_)) {
            to
        } else {
            from
        };
        tab.choice.set(&view, from.min(to)..from.max(to) + 1, *on);
        tab.choice.cursor = view.items.get(to).copied();
        if tab.choice.marks.len() != before || tab.choice.cursor != cursor {
            self.choice_moved(id);
        }
    }
}
