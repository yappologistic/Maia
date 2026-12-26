//! Names from the top down, in as many columns as it takes, with the list moving to the side.

use std::sync::Arc;

use maia_fs::view::View;
use maia_ui::{Look, style};
use rune::{Cursor, El, Transition, Tx, WheelEvent};

use super::{
    Flow, Laid, Line, ROW, Sizes, Ways, glide::glides, handled, heading, item_key, keeps_place,
    sign_of, tells_what_is_seen,
};
use crate::app::App;
use crate::panel::Panel;

const EDGE: f32 = 6.0;
/// Room before the columns of a group.
const APART: f32 = 10.0;

pub(super) fn lay(view: &View, look: &Look, room: [f32; 2]) -> Laid {
    let high = look.row();
    // Groups begin a column; their headings are all on one line above the names.
    let above = if view.groups.is_empty() { 0.0 } else { high };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a screen has not that many rows"
    )]
    let across = ((room[1] - EDGE * 2.0 - above) / high).floor().max(1.0) as usize;
    // Lines stand beside each other here: one is as "high" as a column of names is wide.
    let wide = (250.0 * look.room.max(0.8)).round();
    // A narrow panel shows one column, with the marks at its end.
    let wide = wide.min((room[0] - EDGE * 2.0).max(120.0));
    let sizes = Sizes {
        wide: high,
        high: wide,
        head: APART,
        across,
    };
    Laid {
        flow: Flow::new(view, sizes),
        sizes,
        along: true,
        inset: [EDGE, EDGE + above],
    }
}

pub(super) fn names(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let laid = Arc::new(lay(&tab.view, &app.look, room));
    let (tab_id, count) = (tab.id, laid.flow.lines());
    let (view, build) = (Arc::clone(&tab.view), Arc::clone(&laid));
    let (keys, wide) = (Arc::clone(&laid), Arc::clone(&laid));
    let columns = rune::row()
        .key("columns")
        .h_full()
        .virtual_cols(
            count,
            laid.sizes.high,
            move |_: &App, at| line_key(&keys.flow, &view, at).into(),
            move |app: &App, at| {
                let Some(panel) = app.panels.get(id).filter(|panel| panel.tab().id == tab_id)
                else {
                    return rune::el();
                };
                app.seek(column(app, panel, &build, at))
            },
        )
        .virtual_rows_version((
            tab_id,
            tab.version,
            app.learned,
            app.presses.asked,
            laid.sizes.across,
        ))
        .virtual_row_heights(move |_: &App, at| wide.flow.line_height(at));
    let columns = tells_what_is_seen(columns, id, tab_id, &laid);
    let list = rune::row()
        .size(room[0], room[1])
        .px(EDGE)
        .py(EDGE)
        .scroll_x()
        .child(columns)
        .on_background_press(move |app: &mut App, tx: &mut Tx| app.blank_pressed(id, tx))
        .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
            let wheel = app.wheel_way(wheel);
            // A wheel that only turns one way moves the list the way it goes.
            let way = wheel.dy.abs() > wheel.dx.abs() && !wheel.mods.ctrl;
            let Some(tab) = app.tab_of(id).filter(|_| way) else {
                return false;
            };
            tx.scroll_to_instant(super::key(tab), (tab.scroll - wheel.dy).max(0.0), 0.0);
            tx.live_only();
            true
        });
    keeps_place(
        &app.look,
        super::band::starts(list, id),
        id,
        tab,
        Ways::Along,
    )
}

/// The key of a line: its first item's, which stays while the lines above change.
pub(super) fn line_key(flow: &Flow, view: &View, at: usize) -> String {
    match flow.line(at) {
        Some(Line::Head(group)) => format!("g{group}"),
        Some(Line::Items(places)) => {
            format!(
                "l{}",
                view.items.get(places.start).copied().unwrap_or_default()
            )
        }
        None => String::new(),
    }
}

fn column(app: &App, panel: &Panel, laid: &Laid, at: usize) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let wide = laid.flow.line_height(at);
    let high = laid.sizes.wide;
    let body = rune::col().w(wide).h_full().pr(4.0);
    match laid.flow.line(at) {
        Some(Line::Head(group)) => {
            // It reaches over the columns of its group, which come after it.
            let wide = laid.sizes.high;
            let heading = heading(look, panel.id, tab, group, high).w(wide);
            rune::el()
                .size(APART, high)
                .child(heading.pin(Some(0.0), Some(0.0), None, None))
        }
        Some(Line::Items(places)) => {
            let items = tab.view.items.get(places).unwrap_or_default();
            let above = if tab.view.groups.is_empty() {
                0.0
            } else {
                high
            };
            body.pt(above).children(items.iter().map(|id| {
                let name = name(app, panel, *id, high);
                glides(tab, *id, rune::row().h(high).w_full().child(name))
            }))
        }
        None => body,
    }
}

fn name(app: &App, panel: &Panel, id: u32, high: f32) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let Some(item) = tab.item(id) else {
        return rune::el().h(high);
    };
    let c = &look.colors;
    let chosen = tab.choice.marks.has(id);
    let ink = if chosen { c.on_selected } else { c.ink };
    let name = super::name_text(app, tab, &item, style::TEXT, ink);
    let name = app.rename_field(tab, id).unwrap_or(name);
    let grip = rune::row()
        .key("name")
        .h(high)
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .items_center()
        .child(sign_of(app, tab, id, &item, ROW))
        .child(name.truncate_middle().shrink().min_w(0.0));
    let row = rune::row()
        .key(item_key(id))
        .h(high)
        .w_full()
        .px(8.0)
        .items_center()
        .transition(Transition::none())
        .cursor(Cursor::Default)
        .child(handled(app, panel.id, tab, id, grip, true))
        .child(rune::el().grow(1.0))
        .children(crate::git::at_end(look, tab, id));
    handled(
        app,
        panel.id,
        tab,
        id,
        super::dressed(app, panel, id, &item, row),
        chosen,
    )
}
