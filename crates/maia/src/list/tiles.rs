//! Items as pictures with their names below.

use std::sync::Arc;

use maia_fs::look::SortKey;
use maia_fs::view::View;
use maia_ui::{Look, line, style};
use rune::{Align, El, ScrollSpec, Tx};

use super::below::below;
use super::{
    Flow, Laid, Line, Mode, Sizes, Ways, boxes, cards, cells, handled, heading, heading_high,
    item_key, keeps_place, sign_of, tells_what_is_seen,
};
use crate::app::App;
use crate::inspect::{hand, mac_sheet, thumbnail};
use crate::panel::Panel;
use crate::tab::Tab;

const EDGE: f32 = 8.0;
/// Around the picture in its tile, and between it and the name.
const INSIDE: f32 = 8.0;
/// The height of a line of a name.
const LINE: f32 = 16.0;

/// In the style of macOS: how far the ground of a chosen item goes beyond its picture, the corner of
/// that and of the ground of its name, and what is beside the name.
const BEYOND: f32 = 4.0;
const CORNERS: [f32; 2] = [6.0, 5.0];
const BESIDE: f32 = 4.0;

/// In the style of macOS: how much wider and higher than its picture a tile is, what is left of the
/// first one, above the picture, and between it and the name, and how high a line of the name is.
/// Tiles have one size there however wide the list is, and the rest of it stays empty at its end.
const MAC_MORE: f32 = 48.0;
const MAC_EDGE: f32 = 10.0;
const MAC_INSIDE: f32 = 14.0;
const MAC_APART: f32 = 6.0;
const MAC_LINE: f32 = 17.0;

/// What is around the tiles: above the first and before each line.
fn around(look: &Look) -> [f32; 2] {
    if look.is_mac() {
        [0.0, MAC_EDGE]
    } else {
        [EDGE, EDGE]
    }
}

/// What is above the picture in a tile.
fn inside(look: &Look) -> f32 {
    if look.is_mac() { MAC_INSIDE } else { INSIDE }
}

/// The mark of the item that the keyboard is at in the style of macOS, around the ground that its
/// picture has when it is chosen.
fn ring(look: &Look) -> El {
    let side = Some(-BEYOND - 2.0);
    rune::el()
        .pin(side, side, side, side)
        .radius(look.corner(CORNERS[0]) + 2.0)
        .border(2.0, look.colors.cursor)
        .inert()
}

/// The picture and the name of an item that `is_chosen` on their grounds, as Finder has them.
fn on_grounds(look: &Look, [picture, name]: [El; 2], is_chosen: bool, has_keys: bool) -> [El; 2] {
    let c = &look.colors;
    let grey = c.ink.alpha(if c.dark { 0.094 } else { 0.114 });
    let behind = is_chosen.then(|| {
        let side = Some(-BEYOND);
        rune::el()
            .pin(side, side, side, side)
            .radius(look.corner(CORNERS[0]))
            .fill(grey)
            .inert()
    });
    let picture = rune::el().children(behind).child(picture);
    let name = rune::row()
        .shrink()
        .min_w(0.0)
        .px(BESIDE)
        .radius(look.corner(CORNERS[1]))
        .child(name.shrink().min_w(0.0));
    let name = if is_chosen {
        name.fill(super::mac_chosen(c, has_keys))
    } else {
        name
    };
    [picture, name]
}

/// How wide a tile is at least and how high it is, for pictures of `size`.
fn tile(look: &Look, size: f32) -> [f32; 2] {
    if look.is_mac() {
        return [size + MAC_MORE; 2];
    }
    [
        size * 1.17 + 34.0,
        size + INSIDE * 2.0 + 4.0 + LINE * 2.0 + detail(look, size),
    ]
}

/// The room for a line about the item: large tiles have it, but not those of macOS.
fn detail(look: &Look, size: f32) -> f32 {
    if size >= 88.0 && !look.is_mac() {
        LINE
    } else {
        0.0
    }
}

pub(super) fn lay(tab: &Tab, look: &Look, size: f32, room: [f32; 2]) -> Laid {
    let view: &View = &tab.view;
    let inset = around(look);
    let is_mac = look.is_mac();
    let inner = if is_mac {
        room[0] - MAC_EDGE
    } else {
        room[0] - EDGE * 2.0
    };
    let inner = inner.max(1.0);
    let are_cards = cards::are_there(look, tab);
    let [least, high] = if are_cards {
        cards::cell(size)
    } else {
        tile(look, size)
    };
    let across = (inner / least).floor().max(1.0) as usize;
    let wide = if are_cards || is_mac {
        least.min(inner)
    } else {
        inner / across as f32
    };
    let gap = if are_cards {
        cards::APART
    } else if is_mac {
        (MAC_MORE * (look.room - 1.0)).round()
    } else {
        (6.0 * look.room).round()
    };
    let sizes = Sizes {
        wide,
        high: high + gap,
        head: heading_high(look, look.row() + 4.0, false),
        first: heading_high(look, look.row() + 4.0, true),
        across,
    };
    Laid {
        flow: Flow::new(view, sizes),
        sizes,
        along: false,
        inset,
        free: if is_mac {
            [MAC_MORE / 2.0 - BEYOND, MAC_INSIDE - BEYOND]
        } else {
            [0.0; 2]
        },
    }
}

pub(super) fn tiles(app: &App, panel: &Panel, size: f32, room: [f32; 2]) -> El {
    let (tab, id) = (panel.tab(), panel.id);
    let laid = Arc::new(lay(tab, &app.look, size, room));
    let under = panel.under(&app.look);
    let (tab_id, count) = (tab.id, laid.flow.lines());
    let (view, build) = (Arc::clone(&tab.view), Arc::clone(&laid));
    let (keys, highs) = (Arc::clone(&laid), Arc::clone(&laid));
    let [above, before] = around(&app.look);
    let beyond = if app.settings.scroll_beyond {
        room[1] * 0.5
    } else {
        EDGE
    };
    let rows = rune::col()
        .key("rows")
        .w_full()
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            count,
            laid.sizes.high,
            move |_: &App, at| super::names::line_key(&keys.flow, &view, at).into(),
            move |app: &App, at| {
                let Some(panel) = app.panels.get(id).filter(|panel| panel.tab().id == tab_id)
                else {
                    return rune::el();
                };
                app.seek(shelf(app, panel, &build, at, size))
            },
        )
        .virtual_rows_version((
            tab_id,
            tab.version,
            app.learned,
            (app.input.presses.asked, app.input.by_keys),
            laid.sizes.across,
        ))
        .virtual_row_heights(move |_: &App, at| highs.flow.line_height(at));
    let rows = tells_what_is_seen(rows, id, tab_id, &laid);
    let list = rune::col()
        .size(room[0], room[1])
        .scroll(ScrollSpec::default())
        .pl(before)
        .pr(if app.look.is_mac() { 0.0 } else { EDGE })
        .pt(above + under)
        .pb(beyond)
        .child(rows)
        .on_background_press(move |app: &mut App, tx: &mut Tx| app.blank_pressed(id, tx));
    keeps_place(&app.look, super::band::starts(list, id), panel, Ways::Down)
}

/// Where the sign of the item `id` of `tab` is in the list, which has `room`, and how large.
pub fn sign_at(tab: &Tab, look: &Look, id: u32, room: [f32; 2]) -> Option<([f32; 2], f32)> {
    let Mode::Tiles(size) = tab.mode() else {
        return None;
    };
    let laid = lay(tab, look, size, room);
    let (down, across) = laid.flow.corner(tab.view.place(id)?)?;
    let [aside, below] = if cards::are_there(look, tab) {
        cards::sign_in(size)
    } else {
        [(laid.sizes.wide - size) / 2.0, inside(look)]
    };
    let left = laid.inset[1] + across + aside;
    let top = (down - f64::from(tab.scroll)) as f32 + laid.inset[0] + below;
    Some(([left, top], size))
}

/// How much light the small pictures take from what is as high as the glass of the toolbar: 0 where
/// all is white, 1 where all is black.
pub(super) fn dark_under(app: &App, panel: &Panel, size: f32) -> f32 {
    let (tab, room) = (panel.tab(), panel.room);
    if room[0] <= 0.0 {
        return 0.0;
    }
    let laid = lay(tab, &app.look, size, room);
    let below = if cards::are_there(&app.look, tab) {
        cards::sign_in(size)[1]
    } else {
        inside(&app.look)
    };
    // Where the glass begins, from the top of the first line
    let [above, high_glass] = crate::chrome::MAC_GLASS;
    let top = f64::from(tab.scroll - panel.under(&app.look) - laid.inset[0] + above);
    let band = [top, top + f64::from(high_glass)];
    let mut dark = 0.0;
    for place in laid
        .flow
        .touched([0.0, room[0]], band)
        .into_iter()
        .flatten()
    {
        let missing = || {
            let id = *tab.view.items.get(place)?;
            let picture = thumbnail(app, tab, id, &tab.item(id)?, size)?;
            let [red, green, blue] = picture.colours.tone?.map(|part| f32::from(part) / 255.0);
            let [wide, high] = mac_sheet(app, &picture, size);
            let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
            let [from, _] = laid.flow.span(place)?;
            let from = (from - top) as f32 + below + (size - high) / 2.0;
            let seen = (from + high).min(high_glass) - from.max(0.0);
            Some((1.0 - light) * wide * seen.max(0.0))
        };
        dark += missing().unwrap_or(0.0);
    }
    dark / (room[0] * high_glass)
}

fn shelf(app: &App, panel: &Panel, laid: &Laid, at: usize, size: f32) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let high = laid.flow.line_height(at);
    match laid.flow.line(at) {
        Some(Line::Head(group)) => heading(look, panel.id, tab, group, high),
        Some(Line::Items(places)) => {
            let items = tab.view.items.get(places).unwrap_or_default();
            rune::row()
                .h(high)
                .w_full()
                .children(items.iter().map(|id| {
                    rune::col().w(laid.sizes.wide).items_center().child(one(
                        app,
                        panel,
                        *id,
                        [size, laid.sizes.wide],
                    ))
                }))
        }
        None => rune::el(),
    }
}

/// Letters that a line of a small tile has room for at least.
const SHORT: usize = 12;

/// Whether the last word of a name is one that a line has room for with its ending: it goes to the
/// next line whole then, and not the ending by itself.
fn ends_in_a_word(name: &str) -> bool {
    let word = name.rsplit_once(' ').map(|(_, word)| word);
    word.is_some_and(|word| word.chars().count() <= SHORT)
}

/// Lets a name go on in the next line before its ending, so that it is not broken inside of it.
/// `places` are letters of the name.
fn in_two((mut name, mut places): (String, Vec<usize>)) -> (String, Vec<usize>) {
    /// It has no width, and a line may end there.
    const BREAK: char = '\u{200b}';
    if let Some(at) = name.rfind('.').filter(|at| *at > 0) {
        let before = name.get(..at).map_or(0, |name| name.chars().count());
        for place in places.iter_mut().filter(|place| **place >= before) {
            *place += 1;
        }
        name.insert(at, BREAK);
    }
    (name, places)
}

/// The item `id` with a picture of `size`, in a cell that is `room` wide.
fn one(app: &App, panel: &Panel, id: u32, [size, room]: [f32; 2]) -> El {
    let (look, tab) = (&app.look, panel.tab());
    if cards::are_there(look, tab) {
        return cards::one(app, panel, id, [size, room]);
    }
    let [wide, high] = tile(look, size);
    let Some(item) = tab.item(id) else {
        return rune::el().size(wide, high);
    };
    let c = &look.colors;
    let chosen = tab.choice.marks.has(id);
    // In the style of macOS only the name has the ground of the accent, and so it alone is white.
    let has_keys = app.list_has_keys(panel.id);
    let name_inks = super::inks_of(look, chosen, has_keys);
    let inks = if look.is_mac() {
        c.inks(false)
    } else {
        c.inks(chosen)
    };
    let font = style::META.lh(if look.is_mac() { MAC_LINE } else { LINE });
    let bar = app.meter_of_drive(tab, id);
    let found = super::name_found(app, tab, &item);
    let lines = if bar.is_some() { 1 } else { 2 };
    let name = if look.is_mac() {
        below(&found, wide - BESIDE * 2.0, lines, font, name_inks)
    } else {
        let (name, places) = if look.is_windows() && ends_in_a_word(&found.0) {
            found
        } else {
            in_two(found)
        };
        maia_ui::found(&name, &places, font, name_inks)
            .wrap_anywhere()
            .max_lines(lines)
            .align(Align::Center)
    };
    let field = app.rename_field(tab, id, true);
    let is_renamed = field.is_some();
    let name = field.unwrap_or_else(|| if look.is_mac() { name } else { name.w_full() });
    let words = (detail(look, size) > 0.0).then(|| {
        let column = match tab.settings.sort {
            SortKey::Modified => maia_fs::look::Column::Modified,
            SortKey::Type => maia_fs::look::Column::Type,
            _ => maia_fs::look::Column::Size,
        };
        cells::say(app, tab, id, &item, column)
    });
    let mark = crate::git::in_words(look, tab, id).map(str::to_owned);
    let label = words
        .iter()
        .chain(&mark)
        .fold(item.text().into_owned(), |label, words| {
            format!("{label}, {words}")
        });
    let about = words.map(|words| {
        line(words, style::SMALL.lh(LINE), inks.more)
            .align(Align::Center)
            .w_full()
    });
    let picture = super::pale_sign(app, tab, id, sign_of(app, tab, id, &item, size));
    let picture = crate::git::at_corner(look, tab, id, size, picture);
    let [picture, name] = if look.is_mac() && !is_renamed {
        on_grounds(look, [picture, name], chosen, has_keys)
    } else {
        [picture, name]
    };
    let picture = if look.is_mac() && has_keys && app.marks_cursor(tab, id) {
        picture.child(ring(look))
    } else {
        picture
    };
    let mark = boxes::at_corner(app, panel.id, tab, id, &item);
    let body = rune::col()
        .key(item_key(tab, id))
        .items_center()
        .hover_group_pointer()
        .child(picture);
    let (body, mark) = if look.is_mac() {
        // It is as large as what is seen of it, and what is around it belongs to the list.
        let needs_room = is_renamed || bar.is_some();
        let name = rune::col().mt(MAC_APART).items_center().child(name);
        let name = if needs_room {
            name.w(wide - INSIDE * 2.0)
        } else {
            name.max_w(wide)
        };
        (body.child(name.children(bar)), mark)
    } else {
        let name = rune::col().w_full().mt(4.0).child(name);
        let body = body
            .size(wide, high)
            .px(INSIDE)
            .pt(INSIDE)
            .child(name.children(bar).children(about))
            .children(mark);
        (body, None)
    };
    let body = if item.is_folder() && tab.is_real() {
        hand::comes_out_of(
            body,
            hand::Folder {
                panel: panel.id,
                id,
            },
        )
    } else {
        body
    };
    let body = handled(
        panel.id,
        id,
        super::dressed(app, panel, id, &item, body).label(label),
        true,
    );
    if look.is_mac() {
        rune::col()
            .size(wide, high)
            .pt(MAC_INSIDE)
            .items_center()
            .hover_group_pointer()
            .child(body)
            .children(mark)
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_last_word_keeps_its_ending() {
        assert!(ends_in_a_word("Holiday plan.docx"));
        assert!(
            !ends_in_a_word("Holiday-plan.docx"),
            "there is one word only"
        );
        assert!(
            !ends_in_a_word("The Understanding.docx"),
            "it is too long for a line"
        );
    }

    #[test]
    fn a_name_may_go_on_before_its_ending() {
        let in_two = |name: &str, places: &[usize]| in_two((name.into(), places.into()));
        let (name, places) = in_two("\u{e9}t\u{e9}.tar.gz", &[0, 6, 7, 8]);
        assert_eq!(name, "\u{e9}t\u{e9}.tar\u{200b}.gz");
        assert_eq!(places, [0, 6, 8, 9]);
        for name in ["Makefile", ".bashrc", ""] {
            assert_eq!(in_two(name, &[0]), (name.to_owned(), vec![0]));
        }
    }
}
