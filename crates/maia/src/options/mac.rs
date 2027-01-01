//! Options in the manner of a settings window of macOS: the parts are on a panel of glass at the left
//! with the field that finds an option over them, and what belongs to the part that is shown stands
//! beside it in cards, under its name.
//!
//! It lies over the window it was opened from, and the button that closes it is where a window has
//! that. The two beside it can do nothing, as in every settings window.

use maia_ui::{Look, Pane, line};
use rune::{Cx, El};

use super::Options;
use super::view::{find, list, side};
use crate::app::App;

/// Its size where the window has the room, and its corner.
const SIZE: [f32; 2] = [780.0, 625.0];
const CORNER: f32 = 26.0;
/// How wide the panel with the parts is, with names and with signs only, and how far from the edges.
const PANEL: [f32; 2] = [215.0, 52.0];
const APART: f32 = 8.0;
/// The bar with the name of the part, and where the buttons of a window are in it.
const BAR: f32 = 52.0;
const LIGHTS: f32 = 19.0;
const LIGHT: f32 = 14.0;
/// From the panel to the cards, and from those to the edge.
const BESIDE: f32 = 20.0;
/// Under this the parts are signs only.
const NARROW: f32 = 640.0;

/// The whole, over the window.
pub(super) fn view(it: &Options, app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    let (wide, high) = cx.window_size();
    let whole = SIZE[0].min(wide - 32.0);
    let named = wide >= NARROW;
    let nav = if named { PANEL[0] } else { PANEL[1] };
    let room = whole - nav - APART - 2.0 * BESIDE;

    let lights = named.then(|| lights(look));
    let found = named.then(|| {
        rune::row()
            .w_full()
            .px(10.0)
            .pb(8.0)
            .child(find(it, look).w_full())
    });
    let panel = rune::col()
        .w(nav)
        .h_full()
        .child(rune::row().w_full().h(BAR - APART + 1.0).children(lights))
        .children(found)
        .child(side(it, look, named, nav).shrink().min_h(0.0));
    let panel = look.glass_ground(panel, Pane::Panel, look.within(CORNER, APART));

    let name = if it.searches() {
        "Results"
    } else {
        it.part.name()
    };
    let bar = rune::row()
        .w_full()
        .h(BAR)
        .px(BESIDE)
        .gap(10.0)
        .items_center()
        .children((!named).then(|| close(look)))
        .child(
            line(name, look.title(), look.title_ink())
                .role("heading")
                .grow(1.0),
        )
        .children((!named).then(|| find(it, look).w(160.0)));
    let content = rune::col()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .child(bar)
        .child(list(it, app, room, BESIDE));

    let window = rune::row()
        .key("options")
        .role("dialog")
        .label("Options")
        .w(whole)
        .h(SIZE[1].min(high - 32.0))
        .modal_tx(true, Options::leave)
        .child(rune::row().h_full().padding(APART).pr(0.0).child(panel))
        .child(content);
    maia_ui::as_window(look, "options", window, CORNER)
}

/// The button that closes it, as windows of macOS have it.
fn close(look: &Look) -> El {
    maia_ui::closing_light(look, "options/close", LIGHT).on_press(Options::leave)
}

/// The same and the two beside it, which a settings window has and which do nothing there.
fn lights(look: &Look) -> El {
    let idle = || {
        rune::el()
            .size(LIGHT, LIGHT)
            .radius(LIGHT / 2.0)
            .fill(look.colors.ink.alpha(0.18))
            .inert()
            .a11y_hidden()
    };
    rune::row()
        .h_full()
        .pl(LIGHTS - APART)
        // Their middle is that of the bar, which begins at the edge of the window.
        .pb(APART / 2.0 + 1.0)
        .gap(9.0)
        .items_center()
        .child(close(look))
        .child(idle())
        .child(idle())
}
