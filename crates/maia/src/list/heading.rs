//! The heading of a group in the style of macOS: its name alone, in small letters over the names of
//! its items, with room above it.

use std::rc::Rc;

use maia_fs::view::Group;
use maia_ui::{Look, chevron, line, style};
use rune::{El, Tx};

use super::Mode;
use crate::app::App;
use crate::panels::Id;
use crate::tab::Tab;

/// How high a heading is, as in Finder, and how much of that is what can be pressed, at its lower
/// end. The first one has nothing above it and is only that.
const HIGH: f32 = 53.0;
const LINE: f32 = 28.0;
/// Where its name begins: over those of the items in rows, and over the pictures.
const OVER_ROWS: f32 = 37.0;
const OVER_TILES: f32 = 20.0;
/// The arrow before it, which shows while the pointer is there or the group is folded.
const ARROW: f32 = 15.0;

/// How high the heading of a group is where the other styles have one of `usual` points, for the
/// first group or one further down.
pub(super) fn high(look: &Look, usual: f32, is_first: bool) -> f32 {
    match (look.is_mac(), is_first) {
        (false, _) => usual,
        (true, true) => LINE,
        (true, false) => HIGH,
    }
}

/// The heading of `group`, `high` points high.
pub(super) fn heading(look: &Rc<Look>, panel: Id, tab: &Tab, group: &Group, high: f32) -> El {
    let c = &look.colors;
    let before = match tab.mode() {
        Mode::Tiles(_) => OVER_TILES,
        _ => OVER_ROWS,
    };
    let is_folded = group.closed;
    let on_hover = |el: El| {
        if is_folded {
            el
        } else {
            el.group_opacity(0.0, 1.0)
        }
    };
    let arrow = rune::icon(chevron(!is_folded), ARROW).color(c.quiet).pin(
        Some(before - ARROW - 3.0),
        Some((LINE.min(high) - ARROW) / 2.0),
        None,
        None,
    );
    let (pressed, asked) = (group.label.clone(), group.label.clone());
    let row = rune::row()
        .h(LINE.min(high))
        .w_full()
        .pl(before)
        .gap(6.0)
        .items_center()
        .hover_group()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .label(format!(
            "{}, {}",
            group.label,
            maia_base::say::count(group.count, "item", "items")
        ))
        .expanded(!is_folded)
        .focusable(true)
        .press_on_return()
        .focus_ring(3.0, 0.0, look.ring())
        .child(on_hover(arrow))
        .child(line(group.label.clone(), style::HEAD, c.quiet))
        .child(on_hover(line(
            maia_base::say::number(group.count as u64),
            style::HEAD,
            c.quiet,
        )))
        .on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(tab) = app.tab_of_mut(panel) {
                tab.fold_group(&pressed);
            }
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.group_menu(panel, asked.clone(), tx);
        });
    rune::col().h(high).w_full().justify_end().child(row)
}
