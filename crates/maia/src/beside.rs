//! The body of a panel: its list with what belongs to it, what stands beside that, and the line
//! between the two.

use maia_ui::{Look, Whence};
use rune::{Cursor, Drag, El, Phase, Tx};

use crate::app::App;
use crate::chrome;
use crate::frame::Rect;
use crate::inspect;
use crate::list;
use crate::page;
use crate::panel::Panel;

/// What there is of the line to take hold of.
const HOLD: f32 = 9.0;

/// What stands beside the list of a panel, or below it.
pub struct Beside {
    pub el: El,
    /// The size of the list with what belongs to it.
    pub list: [f32; 2],
    /// The line between the two.
    pub line: Line,
}

/// What `panel` shows below its bar. `rect` is the whole panel, and `top` how far down in it this
/// begins.
pub fn body(app: &App, panel: &Panel, rect: Rect, top: f32) -> El {
    let room = Rect {
        y: rect.y + top,
        h: (rect.h - top).max(0.0),
        ..rect
    };
    let tab = panel.tab();
    let beside = match &tab.page {
        // It has a foot of its own when it needs one.
        Some(page) if tab.hides_list() => return page.view(app, panel, [room.w, room.h]),
        Some(page) => Some(page::beside(app, panel, page.as_ref(), room)),
        None => match inspect::beside(app, panel, room) {
            Some(Ok(beside)) => Some(beside),
            Some(Err(alone)) => return alone,
            None => None,
        },
    };
    // It may begin higher, under the toolbar. What stands beside it does not.
    let under = if panel.under(&app.look) > 0.0 {
        top
    } else {
        0.0
    };
    let list = beside.as_ref().map_or([room.w, room.h], |it| it.list);
    let list = [list[0], list[1] + under];
    // The list is the same one with and without something beside it, and stays where it is.
    let body = rune::el()
        .size(room.w, room.h + under)
        .child(listed(app, panel, list).key("listed"));
    let look = &app.look;
    // What glides in from the edge or back there is not to be seen beyond it.
    let body = if look.smooth {
        body.clip_soft(0.0)
    } else {
        body
    };
    let Some(Beside { el, line, .. }) = beside else {
        return body;
    };
    let (from, side, far) = if line.beside {
        ([list[0], under], Whence::Right, room.w - list[0])
    } else {
        ([0.0, list[1]], Whence::Below, room.h + under - list[1])
    };
    let at = rune::el().pin(Some(from[0]), Some(from[1]), None, None);
    let at = look.slides(at.key("beside"), side, far);
    let line = line.el(look, room);
    let line = if under > 0.0 {
        rune::el()
            .key("line")
            .pin(Some(0.0), Some(under), None, None)
            .size(room.w, room.h)
            .child(line)
    } else {
        line
    };
    let line = look.slides(line, side, far);
    body.child(at.child(el.instant_changes())).child(line)
}

/// The list of `panel` with its README and its foot, in `size`.
fn listed(app: &App, panel: &Panel, size: [f32; 2]) -> El {
    let room = [size[0], (size[1] - chrome::foot_high(&app.look)).max(0.0)];
    let (readme, high) = inspect::readme(app, panel, room).unzip();
    let list = [room[0], room[1] - high.unwrap_or(0.0)];
    let trip = panel.tab().trip.shown();
    rune::col()
        .size(size[0], size[1])
        .child(app.look.arrives(list::list(app, panel, list), trip))
        .children(readme)
        .child(chrome::foot(app, panel, size[0]))
}

/// The line between a list and what stands beside it or below it.
pub struct Line {
    pub key: String,
    /// How far into the room of both it is.
    pub at: f32,
    /// Whether the two are beside each other, and not one below the other.
    pub beside: bool,
    /// The share of the room that the second has.
    pub share: fn(&App) -> f32,
    /// Gives it another one, or the usual.
    pub give: fn(&mut App, Option<f32>),
}

impl Line {
    /// The line, which can be dragged and jumps back to its usual place at a double click. It
    /// goes last into what holds both sides, whose room in the window is `room`.
    fn el(self, look: &Look, room: Rect) -> El {
        let c = &look.colors;
        let Self {
            key,
            at,
            beside,
            share,
            give,
        } = self;
        let (start, long) = if beside {
            (room.x, room.w)
        } else {
            (room.y, room.h)
        };
        let from = Some(at - HOLD / 2.0);
        let hold = if beside {
            rune::row()
                .pin(from, Some(0.0), None, None)
                .size(HOLD, room.h)
                .cursor(Cursor::ResizeColumn)
        } else {
            rune::row()
                .pin(Some(0.0), from, None, None)
                .size(room.w, HOLD)
                .cursor(Cursor::ResizeRow)
        };
        let laid = |el: El, thick: f32| {
            let at = Some((HOLD - thick) / 2.0);
            if beside {
                el.pin(at, Some(0.0), None, None).size(thick, room.h)
            } else {
                el.pin(Some(0.0), at, None, None).size(room.w, thick)
            }
        };
        let ground = rune::el().fill(c.line);
        let lit = rune::el()
            .radius(1.0)
            .fill(c.accent)
            .group_opacity(0.0, 1.0);
        hold.key(key)
            .hover_group()
            .preserve_focus_on_press(true)
            .on_double_press(move |app: &mut App, _: &mut Tx| give(app, None))
            .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
                if drag.phase == Phase::Down {
                    drag.data = share(app);
                } else if drag.cancelled() {
                    give(app, Some(drag.data));
                } else if drag.phase == Phase::Move {
                    let [x, y] = drag.window_point();
                    let at = if beside { x } else { y };
                    give(app, Some(1.0 - (at - start) / long.max(1.0)));
                    tx.instant();
                }
            })
            .child(laid(ground, 1.0))
            .child(laid(lit, 3.0))
    }
}
