//! The tabs of a panel.

use maia_config::Command;
use maia_ui::{IconButton, icons, line, spinner, style};
use rune::{Drag, El, Phase, Transition, Tx};

use crate::app::App;
use crate::files;
use crate::frame::Rect;
use crate::keys;
use crate::panel::Panel;

/// The width of a tab where there is room, the least it is drawn at, and that of a pinned one.
const WIDE: f32 = 190.0;
const LEAST: f32 = 84.0;
const PINNED: f32 = 38.0;
const HIGH: f32 = 30.0;

/// How wide tabs are when `free` that are not pinned and `pins` that are share `room`.
fn widths(free: usize, pins: usize, room: f32) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "nobody has that many tabs")]
    let (free, pins) = (free.max(1) as f32, pins as f32);
    ((room - 34.0 - pins * (PINNED + 2.0)) / free - 2.0).clamp(LEAST, WIDE)
}

/// The tabs of `panel` at `rect`.
pub fn strip_at(app: &App, panel: &Panel, rect: Rect) -> El {
    rune::row()
        .key(format!("strip/{}", panel.id))
        .pin(Some(rect.x), Some(rect.y), None, None)
        .h(rect.h)
        .max_w(rect.w)
        .items_center()
        .on_secondary_press({
            let id = panel.id;
            move |app: &mut App, _, tx: &mut Tx| app.strip_menu(id, tx)
        })
        .child(strip(app, panel, rect.w))
}

/// The tabs of `panel` in `room` points, and the button for another.
fn strip(app: &App, panel: &Panel, room: f32) -> El {
    let look = &app.look;
    let pins = panel.tabs().iter().filter(|tab| tab.pinned).count();
    let wide = widths(panel.tabs().len() - pins, pins, room);
    let id = panel.id;
    let tabs = (0..panel.tabs().len()).map(|at| tab(app, panel, at, wide));
    let more = IconButton::new(look, format!("new-tab/{id}"), &icons::PLUS, "New tab")
        .keys(keys::caps(&app.keymap, Command::NewTab))
        .size(28.0)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(Command::NewTab, tx);
        })
        .el();
    let list = rune::row()
        .key(format!("tabs/{id}"))
        .role("tablist")
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .items_center()
        .scroll_x()
        .children(tabs);
    rune::row()
        .w_full()
        .gap(4.0)
        .items_center()
        .child(list)
        .child(more)
}

fn tab(app: &App, panel: &Panel, at: usize, wide: f32) -> El {
    let (look, id) = (&app.look, panel.id);
    let c = &look.colors;
    let Some(tab) = panel.tabs().get(at) else {
        return rune::el();
    };
    let front = panel.front() == at;
    let (tab_id, title) = (tab.id, app.title_of(tab));
    let ink = if front { c.ink } else { c.quiet };
    let icon = if tab.is_busy() && !tab.is_real() {
        spinner(look, 14.0, c.quiet)
    } else {
        rune::icon(app.icon_of(tab), 14.0).color(if front { c.accent_text } else { c.faint })
    };
    let close = (!tab.pinned).then(|| {
        IconButton::new(
            look,
            format!("close-tab/{tab_id}"),
            &icons::WINDOW_CLOSE,
            "Close tab",
        )
        .size(24.0)
        .on_press(move |app: &mut App, _: &mut Tx| app.shut_tab(id, tab_id))
        .el()
        .group_opacity(if front { 0.7 } else { 0.0 }, 1.0)
    });
    let width = if tab.pinned { PINNED } else { wide };
    let name = (!tab.pinned).then(|| {
        line(title.clone(), style::LABEL, ink)
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    });
    let mut body = rune::row()
        .key(format!("tab/{tab_id}"))
        .size(width, HIGH)
        .pl(if tab.pinned { 0.0 } else { 10.0 })
        .pr(if tab.pinned { 0.0 } else { 3.0 })
        .gap(7.0)
        .items_center()
        .radius(look.corner(style::CONTROL + 1.0))
        .hover_group()
        .role("tab")
        .label(title)
        .a11y_selected(front)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.accent)
        .motion(look.calm())
        .transition(if look.still {
            Transition::none()
        } else {
            Transition::opacity()
        })
        .child(icon)
        .children(name)
        .children(close);
    if tab.pinned {
        body = body.justify_center();
    }
    body = if front {
        body.fill(c.sheet)
            .shadow(1.0, 3.0, c.shadow.alpha(c.shadow.a * 0.35))
    } else {
        body.hover_fill(c.hover)
    };
    if tab.smart.is_none() {
        let target = files::Target::Tab(tab_id, tab.path.clone());
        body = files::lands(app, body, target);
    }
    body.press_on_down()
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.show_tab(id, tab_id, tx);
        })
        .on_middle_press(move |app: &mut App, _: &mut Tx| {
            // A pin holds a tab against a slip of the hand.
            let tabs = app.panels.get(id).map(Panel::tabs).unwrap_or_default();
            if !tabs.iter().any(|tab| tab.id == tab_id && tab.pinned) {
                app.shut_tab(id, tab_id);
            }
        })
        .on_double_press(move |app: &mut App, _: &mut Tx| {
            let tab = app.tab_of(id).filter(|tab| tab.id == tab_id);
            if let Some(tab) = tab.filter(|tab| tab.is_real()) {
                app.properties_of(vec![tab.path.clone()]);
            }
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.panels.focus(id);
            app.show_tab(id, tab_id, tx);
            app.tab_menu(tx);
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            app.dock_drag(id, tab_id, drag, tx);
            // Among its neighbours, not on its way to a panel.
            let within = drag.y > -HIGH && drag.y < 2.0 * HIGH;
            // With Ctrl it stays where it is, and one like it goes.
            if drag.phase == Phase::Move && within && !tx.mods().ctrl {
                app.drag_tab(id, tab_id, drag.x);
            }
        })
}

impl App {
    /// Moves the tab `tab` when the pointer that carries it is past one of its neighbours. `x` is
    /// where the pointer is, from the tab's left edge.
    fn drag_tab(&mut self, panel: u64, tab: u64, x: f32) {
        let Some(panel) = self.panels.get_mut(panel) else {
            return;
        };
        let Some(at) = panel.tabs().iter().position(|known| known.id == tab) else {
            return;
        };
        // Halfway into the next one, so that it does not jump back and forth.
        if x < -LEAST * 0.5 && at > 0 {
            panel.shift(at, at - 1);
        } else if x > WIDE + LEAST * 0.5 {
            panel.shift(at, at + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_shrink_together_until_they_scroll() {
        assert_eq!(widths(1, 0, 900.0), WIDE);
        let many = widths(6, 1, 900.0);
        assert!(many < WIDE && many > LEAST, "{many}");
        assert!((many + 2.0) * 6.0 + PINNED + 2.0 + 34.0 <= 900.1);
        assert_eq!(widths(40, 0, 900.0), LEAST);
    }
}
