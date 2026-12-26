//! How the stack is drawn.

use maia_fs::listing::Item;
use maia_ui::{line, style, words};
use rune::{Align, Drag, El, Phase, Transition, Tx, WheelEvent};

use super::{ABOVE, BELOW, BESIDE, RAIL, TITLE, middle, runs, side};
use crate::app::App;
use crate::inspect::{has_picture, sign_of};
use crate::list::{self, item_key};
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// How large the first item beside the middle is of that in it, and each after it of the last.
const NEXT: f32 = 0.44;
const AFTER: f32 = 0.8;
/// How much of its place an item without a picture takes.
const SIGN: f32 = 0.62;
/// The longest that the rail and the name get.
const LONGEST: f32 = 680.0;
/// Room at both ends of the rail, which the pointer has as well.
const END: f32 = 12.0;

/// The items of `panel` in `room`, one large in the middle.
pub fn stack(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let at = middle(tab);
    let large = side(room);
    let long = (room[0] - 48.0).min(LONGEST);
    rune::col()
        .key(list::key(tab))
        .size(room[0], room[1])
        .items_center()
        .pt(ABOVE)
        .on_layout(move |app: &mut App, [_, _, wide, high]: [f32; 4]| {
            if let Some(panel) = app.panels.get_mut(id) {
                panel.room = [wide, high];
            }
            app.stack_seen(id);
        })
        .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
            app.stack_wheel(id, &app.wheel_way(wheel), tx)
        })
        .on_background_press(move |app: &mut App, tx: &mut Tx| app.blank_pressed(id, tx))
        .child(rune::el().grow(1.0))
        .child(row(app, panel, at, large, room[0]))
        .child(rune::el().grow(1.0))
        .child(about(app, tab, at, long))
        .child(rail(app, id, tab, at, long))
}

/// The items that stand in sight, on one floor.
fn row(app: &App, panel: &Panel, at: usize, large: f32, wide: f32) -> El {
    let half = wide * 0.5;
    let gap = (large * 0.05).clamp(10.0, 20.0);
    let here = standing(app, panel, at, large);
    let reach = here.as_ref().map_or(0.0, |here| here.size) * 0.5;
    // Outwards from the middle, each a little smaller than the last, until the room ends.
    let side = |after: bool| {
        let (mut x, mut room) = (reach, large * NEXT);
        let cards = (1..=BESIDE).map_while(move |far| {
            let place = if after {
                at.checked_add(far)
            } else {
                at.checked_sub(far)
            };
            let card = standing(app, panel, place?, room).filter(|_| x < half)?;
            let middle = x + gap + card.size * 0.5;
            x = middle + card.size * 0.5;
            room *= AFTER;
            // Those towards the edges are fainter, and gone where the room ends.
            let clear = (1.35 - x / half).clamp(0.0, 0.85);
            let middle = if after { half + middle } else { half - middle };
            Some(card.draw(app, panel, middle, clear, false))
        });
        cards.collect::<Vec<El>>()
    };
    let (before, after) = (side(false), side(true));
    rune::el()
        .key("row")
        .size(wide, large)
        .role("listbox")
        .label("Items")
        .children(before.into_iter().rev())
        .children(here.map(|here| here.draw(app, panel, half, 1.0, true)))
        .children(after)
}

/// An item that stands in the row.
struct Card<'a> {
    id: u32,
    item: Item<'a>,
    size: f32,
}

/// The item at `place` in room of `size`: a picture is as large as it can be, a sign says no more
/// when it is huge.
fn standing<'a>(app: &App, panel: &'a Panel, place: usize, size: f32) -> Option<Card<'a>> {
    let tab = panel.tab();
    let id = tab.view.items.get(place).copied()?;
    let item = tab.item(id)?;
    let size = if has_picture(app, tab, id, &item, size) {
        size
    } else {
        (size * SIGN).round()
    };
    Some(Card { id, item, size })
}

impl Card<'_> {
    /// It stands with its middle at `x`.
    fn draw(&self, app: &App, panel: &Panel, x: f32, clear: f32, is_here: bool) -> El {
        let Self { id, ref item, size } = *self;
        let (look, tab) = (&app.look, panel.tab());
        let c = &look.colors;
        // The one in the middle is chosen as it is; only more than that needs to be told.
        let chosen = tab.choice.marks.has(id);
        let tells = chosen && (tab.choice.marks.len() > 1 || !is_here);
        let sign = sign_of(app, tab, id, item, size);
        let sign = crate::git::at_corner(look, tab, id, size, sign);
        let sign = rune::el().label(item.text()).child(sign);
        let grip = list::handled(app, panel.id, tab, id, sign, true);
        let pale = tab.is_faint(id) || app.is_cut(tab, id);
        let card = rune::col()
            .key(item_key(id))
            .size(size, size)
            .justify_end()
            .items_center()
            .role("option")
            .label(item.text())
            .a11y_selected(chosen)
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .opacity(if pale { clear * 0.5 } else { clear });
        let card = if tells {
            let ring = rune::el()
                .pin(Some(-6.0), Some(-6.0), Some(-6.0), Some(-6.0))
                .radius(look.corner(style::SHEET))
                .fill(c.selected)
                .a11y_hidden();
            card.child(ring)
        } else {
            card
        }
        .child(grip);
        let card = crate::files::lands_on_item(app, tab, id, item, card);
        list::handled(app, panel.id, tab, id, card, true)
            .pin(Some(x - size * 0.5), None, None, Some(0.0))
            .motion(look.calm())
            .transition(if look.still {
                Transition::none()
            } else {
                Transition::opacity()
            })
    }
}

/// The name of the item in the middle and what it is.
fn about(app: &App, tab: &Tab, at: usize, long: f32) -> El {
    let c = &app.look.colors;
    let body = rune::col()
        .key("about")
        .size(long, TITLE)
        .mt(BELOW)
        .items_center()
        .gap(4.0);
    let Some((id, item)) = tab
        .view
        .items
        .get(at)
        .and_then(|id| Some((*id, tab.item(*id)?)))
    else {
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

/// The rail through all items, with a word where each run of the order begins.
fn rail(app: &App, panel: Id, tab: &Tab, at: usize, long: f32) -> El {
    let (look, c) = (&app.look, &app.look.colors);
    let count = tab.view.items.len();
    let track = long - END * 2.0;
    let share_of = move |x: f32| (x - END) / track.max(1.0);
    let grip = (track / count.max(1) as f32).clamp(20.0, track);
    let along = |place: usize| place as f32 / count.saturating_sub(1).max(1) as f32;
    let start = END + along(at) * (track - grip);
    let runs = app.views.stacks.runs.of(app, tab);
    let wide = |word: &str| rune::text::measure(word, &[], style::SMALL, None).0;
    let said = runs::fitting(&runs, count, track, wide);
    let peek = app.views.stacks.peek.filter(|(of, _)| *of == tab.id);
    let peek = peek.and_then(|(_, place)| peek_card(app, tab, place, END + along(place) * track));
    rune::el()
        .key("rail")
        .size(long, RAIL)
        .role("slider")
        .label("Place in the list")
        .a11y_value(format!("{} of {count}", (at + 1).min(count)))
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .on_pointer_move_local(move |app: &mut App, at: rune::PointerEvent, tx: &mut Tx| {
            app.rail_pointed(panel, Some(share_of(at.x)), tx);
        })
        .on_hover_change(move |app: &mut App, on, tx: &mut Tx| {
            if !on {
                app.rail_pointed(panel, None, tx);
            }
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
            if drag.phase != Phase::Up {
                app.rail_taken(panel, share_of(drag.x));
            }
        })
        .child(
            rune::el()
                .pin(Some(END), Some(20.0), None, None)
                .size(track, 4.0)
                .radius(2.0)
                .fill(c.press),
        )
        .child(
            rune::el()
                .key("grip")
                .pin(Some(start), Some(19.0), None, None)
                .size(grip, 6.0)
                .radius(3.0)
                .motion(look.calm())
                .fill(c.accent),
        )
        .children(said.into_iter().map(|(x, word)| {
            line(word.to_owned(), style::SMALL, c.quiet)
                .key(format!("run/{x}"))
                .pin(Some(END + x), Some(32.0), None, None)
                .transition(Transition::none())
        }))
        .children(peek)
}

/// The item at `place`, shown above the rail before it is gone to.
fn peek_card(app: &App, tab: &Tab, place: usize, x: f32) -> Option<El> {
    const WIDE: f32 = 220.0;
    let (look, c) = (&app.look, &app.look.colors);
    let id = *tab.view.items.get(place)?;
    let item = tab.item(id)?;
    let name = list::name_of(&item, app.settings.show_ext);
    let card = rune::row()
        .max_w(WIDE)
        .h(36.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .fill(c.raised)
        .border(1.0, c.edge)
        .shadow(4.0, 14.0, c.shadow)
        .child(sign_of(app, tab, id, &item, crate::inspect::ROW))
        .child(
            words(name, style::TEXT, c.ink)
                .nowrap()
                .truncate_middle()
                .shrink()
                .min_w(0.0),
        );
    Some(
        rune::row()
            .key("peek")
            .pin(Some(x - WIDE * 0.5), Some(-24.0), None, None)
            .w(WIDE)
            .justify_center()
            .transition(Transition::none())
            .inert()
            .child(card),
    )
}
