//! The bar at the top, in place of the system's own: it moves the window, and has the tabs of
//! the panels at the top.

use maia_base::can;
use maia_config::Command;
use maia_ui::{IconButton, Look, icons, line, style};
use rune::{Cx, El, MenuItem, Titlebar, Tx};

use super::tabs::{ABOVE, strip_at};
use crate::app::App;
use crate::frame::{Frame, Rect};
use crate::keys;

/// Points of the bar that are always free, to take hold of the window.
const GRIP: f32 = 48.0;

/// What the window asks the system for.
pub fn titlebar() -> Titlebar {
    Titlebar::new(style::BAR).own_frame(true)
}

/// Gives `window` what a program of the system has in its menu at the top of the screen, besides
/// what the system puts there. Everything else is in the menus of the window.
pub fn menus(window: rune::App<App>) -> rune::App<App> {
    if !can::MENU_BAR {
        return window;
    }
    let about = MenuItem::about(Command::About.info().title, |app: &mut App, tx| {
        app.run(Command::About, tx);
    });
    let settings = MenuItem::new("Settings…", |app: &mut App, tx| {
        app.run(Command::Options, tx);
    });
    window.menu_item(about).menu_item(settings)
}

/// The bar of the window.
pub fn title(app: &App, cx: &mut Cx<App>, frame: &Frame) -> El {
    let look = &app.look;
    if app.is_viewing() {
        // The system's buttons lie over all that is drawn here, so they would lie on those of the
        // viewer: a press on one that closes the pictures would close the window.
        cx.set_titlebar(titlebar().controls(false));
    }
    cx.titlebar_height(style::BAR * app.zoom());
    cx.caption_color(app.title_ink());
    let insets = cx.chrome_insets();
    // Apart from the window's own buttons where they are on this side.
    let start = insets.leading + style::GAP;
    let right = frame.bar.w - insets.trailing - 6.0;
    // The tabs begin where the lists do.
    let lists = frame
        .side
        .map_or(start + 38.0, |side| side.w.max(start + 38.0));
    // Its sign is in line with those of the sidebar below it, and the field with the names there.
    let start = start + 4.0;
    // In the manner of Windows it is in one line with the tabs.
    let (top, high) = if look.is_windows() {
        (style::BAR - ABOVE - style::HIGH, style::HIGH)
    } else {
        (0.0, style::BAR)
    };
    let toggle = IconButton::new(look, "toggle-side", &icons::PANEL_LEFT, "Sidebar")
        .keys(keys::caps(&app.keymap, Command::ToggleSidebar))
        .on_press(|app: &mut App, tx: &mut Tx| app.run(Command::ToggleSidebar, tx))
        .el();
    let field = search(app, look);
    let bar = rune::row()
        .key("bar")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(style::BAR)
        .items_center()
        .window_drag();
    let side = rune::row()
        .pin(Some(start), Some(top), None, None)
        .size((lists - start - 8.0).max(30.0), high)
        .items_center()
        .gap(4.0)
        .child(toggle)
        .children(frame.side.is_some().then(|| field.grow(1.0)));
    let top = frame.strips.iter().filter(|(_, rect)| rect.y <= 0.0);
    let tabs = top.filter_map(|(id, rect)| {
        // Room to take hold of the window by stays free beside its buttons.
        let from = rect.x.max(lists);
        let room = (rect.x + rect.w).min(right - GRIP) - from;
        let panel = app.panels.get(*id).filter(|_| room > 0.0)?;
        Some(strip_at(
            app,
            panel,
            Rect {
                x: from,
                w: room,
                ..*rect
            },
        ))
    });
    bar.child(side).children(tabs)
}

/// A button that looks like the field it opens.
fn search(app: &App, look: &Look) -> El {
    let c = &look.colors;
    let row = rune::row()
        .key("search")
        .h(style::HIGH)
        .shrink()
        .min_w(0.0)
        .px(9.0)
        .gap(7.0)
        .items_center()
        .role("button")
        .child(rune::icon(&icons::SEARCH, 15.0).color(c.quiet))
        .child(
            line("Go to…", style::TEXT, c.quiet)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    let keys = keys::caps(&app.keymap, Command::GoTo);
    let row = look.told(row, "Go to a place or run a command", &keys);
    let row = if look.is_windows() {
        let ground = look.field_on_window();
        look.answers(look.like_field(row, ground), Some(ground))
    } else {
        let corner = look.corner(style::CONTROL);
        look.standing(look.answers(row.radius(corner), Some(c.sheet)))
    };
    row.on_press(|app: &mut App, tx: &mut Tx| app.run(Command::GoTo, tx))
}
