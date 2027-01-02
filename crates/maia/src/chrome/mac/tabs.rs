//! The tabs of a panel that has several: parts of one bar, all as wide as each other.

use maia_config::Command;
use maia_ui::{icons, line};
use rune::{El, Tx};

use super::{SMALL, on_glass, small};
use crate::app::App;
use crate::chrome::tabs::{Widths, crowded, played};
use crate::files;
use crate::keys;
use crate::panel::Panel;
use crate::tab::Tab;

/// How high the bar is, what is around it, and how far the tab in front is from its edge.
const HIGH: f32 = 28.0;
const AROUND: f32 = 8.0;
const INSET: f32 = 2.0;
/// What can be pressed to close a tab. Its sign is smaller.
const CLOSE: f32 = 24.0;
/// The button for another tab, and one for the list of all.
const BUTTON: f32 = 28.0;
const GAP: f32 = 4.0;

/// The tabs of `panel`, `wide` points wide.
pub fn strip(app: &App, panel: &Panel, wide: f32) -> El {
    let (look, id) = (&app.look, panel.id);
    let c = &look.colors;
    let count = panel.tabs().len();
    let room = wide - 2.0 * AROUND - BUTTON - GAP;
    let (each, is_crowded) = crowded(count, room - 2.0 * INSET);
    let room = if is_crowded {
        room - BUTTON - GAP
    } else {
        room
    };
    let widths = Widths::even(each);
    let tabs = (0..count).filter_map(|at| {
        let tab = panel.tabs().get(at)?;
        let shown = one(app, panel, tab, at == panel.front(), each);
        Some(look.shares(played(panel, tab, widths, shown), each))
    });
    let list = rune::row()
        .key(format!("tabs/{id}"))
        .role("tablist")
        .size(room.max(0.0), HIGH)
        .px(INSET)
        .radius(look.corner(HIGH / 2.0))
        .clip_rounded(look.corner(HIGH / 2.0))
        .fill(c.ink.alpha(if c.dark { 0.04 } else { 0.1 }))
        .items_center()
        .scroll_x()
        .children(tabs);
    let button = |command: Command, key: &str, icon, name: &str| {
        let button = small(look, format!("{key}/{id}"), icon, name)
            .size(BUTTON)
            .keys(keys::caps(&app.keymap, command))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.panels.focus(id);
                app.run(command, tx);
            })
            .el()
            .radius(look.corner(BUTTON / 2.0));
        on_glass(look, button)
    };
    let new = button(Command::NewTab, "new-tab", &icons::PLUS, "New tab");
    let all = is_crowded.then(|| {
        button(
            Command::TabSearch,
            "all-tabs",
            &icons::CHEVRON_DOWN,
            "All tabs",
        )
    });
    rune::row()
        .key(format!("strip/{id}"))
        .size(wide, crate::frame::mac::TABS)
        .px(AROUND)
        .gap(GAP)
        .items_start()
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.strip_menu(id, tx))
        .child(list)
        .children(all)
        .child(new)
}

/// The tab `tab` of `panel` without what the pointer does with it.
fn one(app: &App, panel: &Panel, tab: &Tab, is_front: bool, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let title = app.title_of(tab);
    let high = HIGH - 2.0 * INSET;
    let sign = tab
        .pinned
        .then(|| rune::icon(app.icon_of(tab), 13.0).color(c.quiet));
    // The ground of the bar takes some of the contrast that the quiet ink has elsewhere.
    let ink = if is_front {
        c.ink
    } else {
        maia_theme::between(c.quiet, c.ink, 0.25)
    };
    let name = (!tab.pinned || wide > 100.0).then(|| {
        line(title.clone(), SMALL, ink)
            .truncate_middle()
            .shrink()
            .min_w(0.0)
    });
    let close = (!tab.pinned).then(|| {
        let (panel, id) = (panel.id, tab.id);
        let button = rune::row()
            .key(format!("close-tab/{id}"))
            .size(CLOSE, CLOSE)
            .center()
            .radius(look.corner(CLOSE / 2.0))
            .role("button")
            .label("Close tab")
            .child(rune::icon(&icons::X, 12.0).color(c.quiet));
        look.answers(button, None)
            .on_press(move |app: &mut App, _: &mut Tx| app.shut_tab(panel, id))
            .pin(Some(2.0), Some((high - CLOSE) / 2.0), None, None)
            .group_opacity(0.0, 1.0)
    });
    let body = rune::row()
        .key(format!("tab/{}", tab.id))
        .size(wide, high)
        .shrink_by(0.0)
        .px(24.0)
        .gap(5.0)
        .center()
        .radius(look.corner(high / 2.0))
        .hover_group()
        .role("tab")
        .label(title)
        .a11y_selected(is_front)
        .focusable(true)
        .focus_ring(2.0, -2.0, look.ring())
        .children(sign)
        .children(name)
        .children(close);
    let body = if tab.is_real() {
        look.helped(body, app.short(&tab.path))
    } else {
        body
    };
    let body = if is_front {
        // As measured in Finder: a pane a little darker than paper, with the light on its edge.
        let (pane, edge) = if c.dark {
            (c.ink.alpha(0.16), rune::Color::WHITE.alpha(0.17))
        } else {
            (maia_theme::between(c.sheet, c.ink, 0.035), c.sheet)
        };
        body.fill(pane)
            .border(1.0, edge)
            .shadow(0.0, 1.0, c.shadow.alpha(c.shadow.a * 0.3))
    } else {
        body.hover_fill(c.ink.alpha(0.05))
    };
    if tab.smart.is_some() {
        return body;
    }
    files::lands(app, body, files::Target::Tab(tab.id, tab.path.clone()))
}
