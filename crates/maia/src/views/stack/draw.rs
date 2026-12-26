//! How the stack is laid out: the name above, the row between, the ticks below.

use maia_theme::Colors;
use maia_ui::{line, style};
use rune::{Align, El, PointerButton, PointerEvent, Tx, WheelEvent};

use super::card::Card;
use super::glow::glow;
use super::row::Row;
use super::{middle, near, ticks};
use crate::app::App;
use crate::list;
use crate::panel::Panel;
use crate::tab::Tab;

/// Pixels asked of a picture for each that the longer side of a card has: it is cut to a square, so
/// its shorter side has to be large enough.
pub const PIXELS: f32 = 1.4;

/// Room at the edges, the name with the line below it, and the ticks with their words.
const EDGE: f32 = 16.0;
const TITLE: f32 = 52.0;
const TICKS: f32 = 48.0;
/// The longest that a name gets.
const LONGEST: f32 = 680.0;

/// The room of the row in that of the whole.
pub fn stage([wide, high]: [f32; 2]) -> [f32; 2] {
    [wide, (high - EDGE * 2.0 - TITLE - TICKS).max(1.0)]
}

/// The items of `panel` in `room` as a row of cards.
pub fn stack(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let at = middle(tab);
    rune::col()
        .key(list::key(tab))
        .size(room[0], room[1])
        .instant_changes()
        .motion(rune::Spring::NONE)
        .items_center()
        .py(EDGE)
        .on_layout(move |app: &mut App, [_, _, wide, high]: [f32; 4]| {
            if let Some(panel) = app.panels.get_mut(id) {
                panel.room = [wide, high];
            }
            app.stack_seen(id);
        })
        .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
            app.stack_wheel(id, &app.wheel_way(wheel), tx)
        })
        .on_background_press(move |app: &mut App, tx: &mut Tx| app.card_pressed(id, None, tx))
        .child(about(app, tab, at, (room[0] - EDGE * 2.0).min(LONGEST)))
        .child(cards(app, panel, at, stage(room)))
        .child(ticks::ticks(app, id, tab, at, [room[0], TICKS]))
}

/// The row, dissolving into the ground at the edges of its `room`.
fn cards(app: &App, panel: &Panel, at: usize, room: [f32; 2]) -> El {
    let tab = panel.tab();
    let row = Row::new(room);
    let card = |place: usize| {
        let id = *tab.view.items.get(place)?;
        let from = place.cast_signed() - at.cast_signed();
        let [_, y] = row.place(from);
        let item = tab.item(id)?;
        (y + row.side > 0.0 && y < room[1]).then_some(Card { id, item, from })
    };
    // From the back to the front, so that each covers those behind it.
    let count = tab.view.items.len();
    let cards: Vec<Card<'_>> = near(at, count).rev().filter_map(card).collect();
    let places: Vec<_> = cards.iter().map(|it| (it.id, row.place(it.from))).collect();
    tab.cards.send(tab, &row, &places, app.look.still);
    rune::el()
        .key("row")
        .size(room[0], room[1])
        .clip_soft(0.0)
        .on_any_press(
            move |app: &mut App, button, at: PointerEvent, tx: &mut Tx| {
                let is_in = (0.0..at.w).contains(&at.x) && (0.0..at.h).contains(&at.y);
                if button == PointerButton::Primary && is_in {
                    app.row_pressed([at.x, at.y], tx);
                } else {
                    tx.live_only();
                }
            },
        )
        .role("listbox")
        .label("Items")
        .children(glow(app, tab, at, &row))
        .children(cards.iter().map(|card| card.draw(app, panel, &row)))
        .children(edges(
            &app.look.colors,
            room,
            (row.side * 0.22).clamp(16.0, 56.0),
        ))
}

/// The ground over the edges of the row's room, `deep` points in. It lies over all cards at once:
/// were each of them to fade, those behind would show through.
fn edges(c: &Colors, [wide, high]: [f32; 2], deep: f32) -> [El; 4] {
    let ground = |far: f32| (far, c.sheet.alpha((1.0 - far) * (1.0 - far)));
    let stops: [_; 6] = std::array::from_fn(|at| ground(at as f32 / 5.0));
    let quarter = std::f32::consts::FRAC_PI_2;
    let edge = |x: f32, y: f32, size: [f32; 2], turned: f32| {
        rune::el()
            .pin(Some(x), Some(y), None, None)
            .size(size[0], size[1])
            .linear_gradient(turned * quarter, stops)
            .inert()
    };
    let (flat, tall) = ([wide, deep], [deep, high]);
    [
        edge(0.0, 0.0, flat, 2.0),
        edge(0.0, high - deep, flat, 0.0),
        edge(0.0, 0.0, tall, 1.0),
        edge(wide - deep, 0.0, tall, 3.0),
    ]
}

/// The name of the item that is out and what it is.
fn about(app: &App, tab: &Tab, at: usize, long: f32) -> El {
    let c = &app.look.colors;
    let body = rune::col()
        .key("about")
        .size(long, TITLE)
        .items_center()
        .gap(4.0);
    let id = tab.view.items.get(at).copied();
    let Some((id, item)) = id.and_then(|id| Some((id, tab.item(id)?))) else {
        return body;
    };
    let name = if let Some(field) = app.rename_field(tab, id) {
        rune::el().w(long.min(420.0)).child(field)
    } else {
        let name = list::name_text(app, tab, &item, style::TITLE, c.ink);
        let path = tab.path_of(id).unwrap_or_default();
        rune::row()
            .max_w(long)
            .items_center()
            .gap(8.0)
            .child(name.truncate_middle().shrink().min_w(0.0))
            .children(list::label_dots(app, &path))
    };
    let what = list::about_item(app, tab, id, &item);
    body.child(name)
        .child(line(what, style::META, c.quiet).align(Align::Center))
}
