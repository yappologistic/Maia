//! Items as rows with columns, and as a tree in which folders open.

use std::sync::Arc;

use maia_base::names::shown;
use maia_fs::listing::Item;
use maia_fs::look::Column;
use maia_fs::view::{Row, View};
use maia_ui::{Look, chevron, icons, line, style};
use rune::{Align, El, ScrollSpec, Tx};

use super::named::named;
use super::titles::titles;
use super::{
    Flow, Keys, Laid, Sizes, Ways, boxes, cells, handled, heading, heading_high, item_key,
    keeps_place, tells_what_is_seen,
};
use crate::app::App;
use crate::manner;
use crate::panel::Panel;
use crate::tab::Tab;

/// Between the edge of the sheet and the rows, and inside a row at its ends.
const EDGE: f32 = 6.0;
pub(super) const INSIDE: f32 = 10.0;
/// The same in the style of macOS, as Finder has them, and the corner of its rows. A row begins with
/// the room for the arrow that opens a folder, which only the tree has here.
const MAC_EDGE: f32 = 10.0;
const MAC_END: f32 = 8.0;
const MAC_ARROW: f32 = 16.0;
pub(super) const MAC_CORNER: f32 = 7.0;
/// Where the line between two chosen rows begins and ends, from the sides of the rows.
const MAC_LINE_FROM: f32 = 30.0;
const MAC_LINE_TO: f32 = 6.0;

/// The room at the ends of the rows.
#[derive(Clone, Copy)]
pub(super) struct Ends {
    /// Between the edge of the list and the rows.
    pub edge: f32,
    /// Inside a row, before its name and after its last column.
    pub start: f32,
    pub end: f32,
}

impl Ends {
    pub fn of(look: &Look, tab: &Tab) -> Self {
        if look.is_mac() {
            Self {
                edge: MAC_EDGE,
                start: if tab.is_tree() { 0.0 } else { MAC_ARROW },
                end: MAC_END,
            }
        } else {
            Self {
                edge: EDGE,
                start: INSIDE,
                end: INSIDE,
            }
        }
    }

    /// Where the first column begins in the list.
    pub const fn first(self) -> f32 {
        self.edge + self.start
    }

    /// What is taken from the columns at both ends.
    const fn all(self) -> f32 {
        self.first() + self.end + self.edge
    }
}

/// Before and after what stands in a column, from its one line to the next.
pub(super) fn beside(look: &Look) -> [f32; 2] {
    if look.is_mac() {
        [7.5, 6.5]
    } else {
        [INSIDE; 2]
    }
}

/// The type of what stands in a column besides the name, and of the titles.
pub(super) fn types(look: &Look) -> [rune::TextStyle; 2] {
    if look.is_mac() {
        [style::TEXT, crate::chrome::MAC_SMALL]
    } else {
        [style::META; 2]
    }
}

/// The room above and below a row that stands by itself.
const APART_ROWS: f32 = 1.0;
/// One level of the tree.
pub(super) fn level(look: &Look) -> f32 {
    if look.is_mac() { 15.0 } else { 18.0 }
}
/// The width of the arrow that opens a folder: enough to hit it.
pub(super) fn arrow_room(look: &Look) -> f32 {
    if look.is_mac() { MAC_ARROW } else { 24.0 }
}

/// What is between the titles and the first row, which goes along with the rows.
fn above(look: &Look) -> f32 {
    if look.is_mac() { 5.0 } else { 2.0 }
}

pub fn lay(view: &View, look: &Look) -> Laid {
    let high = look.row();
    let heads = [true, false].map(|is_first| heading_high(look, high, is_first));
    lay_rows(view, high, heads, above(look))
}

/// The same for rows that are `high`, with the first heading and all others so high, and `above`
/// points before the first row.
pub fn lay_rows(view: &View, high: f32, [first, head]: [f32; 2], above: f32) -> Laid {
    /// A row is hit wherever it is, also where its columns go on beyond the panel.
    const WHOLE_ROW: f32 = 100_000.0;
    let sizes = Sizes {
        wide: WHOLE_ROW,
        high,
        head,
        first,
        across: 1,
    };
    Laid {
        flow: Flow::new(view, sizes),
        sizes,
        free: [0.0; 2],
        along: false,
        inset: [above, 0.0],
    }
}

/// The rows of `panel` under their titles, or `nothing` that stands in their place.
pub(super) fn details(app: &App, panel: &Panel, room: [f32; 2], nothing: Option<El>) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let mut columns = cells::shown_columns(look, tab, &app.engines.around.bin);
    if look.is_windows() && !app.engines.knowledge.adds_up_in(&tab.path) {
        cells::drop_counts(&mut columns, tab);
    }
    let names = if tab.is_tree() && !tab.open.is_empty() {
        cells::NAMES_IN_TREE
    } else {
        cells::NAMES
    };
    let ends = Ends::of(look, tab).all();
    let columns = if look.is_mac() && !tab.shows_drives() {
        cells::fit_as_finder(columns, room[0] - ends)
    } else {
        cells::fit(columns, room[0] - ends, names, |column| {
            cells::is_ordered_by(tab, column) || (column == Column::Size && !tab.shows_drives())
        })
    };
    let wide = columns.iter().map(|(_, width)| width).sum::<f32>() + ends;
    // Halves of points add up to a little more than there is.
    let is_wider = wide > room[0] + 0.5;
    let wide = if is_wider { wide } else { room[0] };
    let head = cells::head(look);
    let columns: Arc<[(Column, f32)]> = columns.into();
    let titles = titles(app, tab, id, &columns, [wide, head], is_wider);
    let below = [room[0], (room[1] - head).max(0.0)];
    let page = |list: El| {
        let page = rune::col().size(room[0], room[1]);
        page.child(titles).child(list)
    };
    if let Some(nothing) = nothing {
        return page(rune::col().size(below[0], below[1]).child(nothing));
    }
    let beyond = if app.settings.scroll_beyond {
        room[1] * 0.5
    } else {
        8.0
    };
    let laid = Arc::new(lay(&tab.view, look));
    let size = [wide, if is_wider { 0.0 } else { MAC_EDGE }];
    let rows = tells_what_is_seen(rows(app, panel, columns, size, &laid), id, tab.id, &laid);
    let left = below[1] - above(look) - laid.flow.height() as f32;
    let empty = (look.is_mac() && left > beyond && manner::has_stripes(&app.settings))
        .then(|| empty_rows(look, &tab.view, laid.flow.lines(), ([wide, left], size[1])));
    let list = rune::col()
        .size(below[0], below[1])
        .scroll(ScrollSpec::default())
        .pt(above(look))
        .pb(if empty.is_some() { 0.0 } else { beyond })
        .child(rows)
        .children(empty);
    let (list, ways) = if is_wider {
        (list.scroll_xy(), Ways::Both)
    } else {
        (list, Ways::Down)
    };
    let list =
        super::band::starts(list, id).on_background_press(move |app: &mut App, tx: &mut Tx| {
            app.blank_pressed(id, tx);
        });
    page(keeps_place(look, list, panel, ways))
}

/// Every row of the list, `wide` points wide; only those that are seen are made. In the style of
/// macOS their stripes begin and end so far from the `side`s.
fn rows(
    app: &App,
    panel: &Panel,
    columns: Arc<[(Column, f32)]>,
    [wide, side]: [f32; 2],
    laid: &Arc<Laid>,
) -> El {
    let (tab, id, high) = (panel.tab(), panel.id, app.look.row());
    let (view, tab_id, keys) = (Arc::clone(&tab.view), tab.id, Keys::of(tab));
    let edge = Ends::of(&app.look, tab).edge;
    let (sizes, highs) = (laid.sizes, Arc::clone(laid));
    let of_head = move |at: usize| if at == 0 { sizes.first } else { sizes.head };
    rune::col()
        .key("rows")
        .w(wide)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            tab.view.rows(),
            high,
            move |_: &App, row| match view.row(row) {
                Some(Row::Item(item)) => keys.key(item).into(),
                Some(Row::Group(at)) => format!("g{at}").into(),
                None => "".into(),
            },
            move |app: &App, row| {
                let Some(panel) = app.panels.get(id).filter(|panel| panel.tab().id == tab_id)
                else {
                    return rune::el().h(high);
                };
                match panel.tab().view.row(row) {
                    Some(Row::Item(item)) => {
                        app.seek(item_row(app, panel, item, (row, side), &columns))
                    }
                    Some(Row::Group(at)) => {
                        let high = of_head(at);
                        app.seek(rune::row().h(high).px(edge).child(heading(
                            &app.look,
                            id,
                            panel.tab(),
                            at,
                            high,
                        )))
                    }
                    None => rune::el().h(high),
                }
            },
        )
        .virtual_rows_version((
            tab_id,
            tab.version,
            app.learned,
            app.input.presses.asked,
            app.input.by_keys,
        ))
        .virtual_row_heights(move |_: &App, row| highs.flow.line_height(row))
}

/// Whether `row` of `view` is one of those with a ground. Finder begins to count below the first
/// heading.
fn is_striped(look: &Look, view: &View, row: usize) -> bool {
    let is_moved = look.is_mac() && !view.groups.is_empty();
    row % 2 == usize::from(!is_moved)
}

/// The ground of every other row of the style of macOS. Where a list goes on beyond its `side`s it
/// has no corners, as in Finder.
fn stripe(look: &Look, el: El, side: f32) -> El {
    let corner = if side > 0.0 { MAC_CORNER } else { 0.0 };
    el.radius(look.corner(corner))
        .continuous_corners()
        .fill(look.colors.stripe)
}

/// The stripes go on in the `room` below the last of so many `lines`, as in Finder, and begin so far
/// from its `side`s.
fn empty_rows(look: &Look, view: &View, lines: usize, (room, side): ([f32; 2], f32)) -> El {
    let high = look.row();
    let count = (room[1] / high).ceil().max(0.0) as usize;
    let stripes = (0..count)
        .filter(|at| is_striped(look, view, lines + at))
        .map(|at| {
            let top = at as f32 * high;
            let el = rune::el().pin(Some(side), Some(top), Some(side), None);
            stripe(look, el.h(high), side)
        });
    rune::el()
        .key("empty")
        .size(room[0], room[1])
        .clip_soft(0.0)
        .inert()
        .children(stripes)
}

/// The line between two chosen rows of the style of macOS, which begins below the name and is at
/// the lower end of the upper one.
fn between_chosen(look: &Look, tab: &Tab, item: &Item<'_>, row: usize, active: bool) -> Option<El> {
    let next = tab.view.row(row.checked_add(1)?)?;
    let is_next = matches!(next, Row::Item(id) if tab.choice.marks.has(id));
    (look.is_mac() && is_next).then(|| {
        let depth = if tab.is_tree() { item.depth() } else { 0 };
        let c = &look.colors;
        let ink = if active {
            c.on_selected.alpha(0.1)
        } else {
            c.ink.alpha(0.05)
        };
        rune::el()
            .pin(
                Some(f32::from(depth) * level(look) + MAC_LINE_FROM),
                None,
                Some(MAC_LINE_TO),
                Some(0.0),
            )
            .h(1.0)
            .fill(ink)
            .inert()
    })
}

/// What a kind has of the room after it in the style of macOS. So "JSON Document" is whole and
/// "JavaScript script" is not, as in Finder.
const MORE_FOR_KINDS: f32 = 2.0;

/// The row of the item `id`, whose stripe is so far from the `side`s in the style of macOS.
fn item_row(
    app: &App,
    panel: &Panel,
    id: u32,
    (row, side): (usize, f32),
    columns: &[(Column, f32)],
) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let high = look.row();
    let Some(item) = tab.item(id) else {
        return rune::el().h(high);
    };
    let c = &look.colors;
    let chosen = tab.choice.marks.has(id);
    let active = app.list_has_keys(panel.id);
    let inks = super::inks_of(look, chosen, active);
    let ends = Ends::of(look, tab);
    let [before, after] = beside(look);
    let cells = columns.iter().map(|&(column, width)| {
        if column == Column::Name {
            return names(app, panel, id, &item, width, inks);
        }
        let is_mac_kind = look.is_mac() && column == Column::Type && !tab.shows_drives();
        let after = if is_mac_kind {
            after - MORE_FOR_KINDS
        } else {
            after
        };
        let cell = rune::row()
            .size(width, high)
            .shrink()
            .pl(before)
            .pr(after)
            .items_center();
        match column {
            Column::Tags => cell.gap(6.0).children(tags(app, tab, id, true, inks.more)),
            Column::Usage => cell.children(usage(app, tab, id, inks.more)),
            _ => {
                let room = cells::room_for_date(look, width);
                let mut text = cells::say_in(app, tab, id, &item, (column, room));
                if is_mac_kind {
                    let whole = cells::whole_kind(app, &item, width - before - after);
                    text = whole.unwrap_or(text);
                }
                if look.is_mac() && column == Column::Size && text.is_empty() {
                    // As Finder says that it does not say it.
                    text.push_str("--");
                }
                let text = line(text, types(look)[0], inks.more);
                // Of a kind Finder leaves out the middle.
                let text = if look.is_mac() && column == Column::Type {
                    text.truncate_middle()
                } else {
                    text.truncate()
                };
                if column.is_number() {
                    cell.justify_end().child(text.align(Align::End))
                } else {
                    cell.child(text)
                }
            }
        }
    });
    // In the manner of Windows each row stands by itself, chosen or not.
    let apart = if look.is_windows() { APART_ROWS } else { 0.0 };
    let body = rune::row()
        .key(item_key(tab, id))
        .h(high - 2.0 * apart)
        .w_full()
        .pl(ends.start)
        .pr(ends.end)
        .items_center()
        .hover_group_pointer()
        .role("row")
        .label(item.text())
        .a11y_selected(chosen)
        .children(cells);
    // A ticked box says it by itself.
    let has_bar = !boxes::is_ticked(app, tab, id);
    let has_stripe =
        !chosen && manner::has_stripes(&app.settings) && is_striped(look, &tab.view, row);
    let is_cut = look.is_mac() && side < ends.edge;
    let mut body = if chosen {
        let body = super::on_chosen(look, body, active).corners(corners(look, tab, row));
        let body = if look.is_mac() {
            body.continuous_corners()
        } else {
            body
        };
        body.children(super::chosen_bar(look, active).filter(|_| has_bar))
            .children(between_chosen(look, tab, &item, row, active))
    } else {
        let body = if look.is_mac() {
            // Lists of macOS do not answer to a pointer that only passes.
            body.radius(look.corner(MAC_CORNER)).continuous_corners()
        } else {
            body.radius(look.corner(style::CONTROL)).hover_fill(c.hover)
        };
        if has_stripe && !is_cut {
            body.fill(c.stripe)
        } else {
            body
        }
    };
    if active && app.marks_cursor(tab, id) {
        body = super::at_keyboard(look, body, chosen);
    }
    let body = super::pale_whole(app, tab, id, body);
    let body = crate::files::lands_on_item(app, tab, id, &item, body);
    let body = handled(panel.id, id, body, chosen && !app.has_band(panel.id));
    let row = rune::row().h(high).w_full().px(ends.edge).py(apart);
    let row = if has_stripe && is_cut {
        stripe(look, row, side)
    } else {
        row
    };
    row.child(body)
}

/// The corners of a chosen `row`: chosen rows next to each other are one piece, where they touch.
fn corners(look: &Look, tab: &Tab, row: usize) -> [f32; 4] {
    let corner = |beside: Option<usize>| match beside.and_then(|row| tab.view.row(row)) {
        Some(Row::Item(id)) if tab.choice.marks.has(id) && !look.is_windows() => 0.0,
        _ if look.is_mac() => look.corner(MAC_CORNER),
        _ => look.corner(style::CONTROL),
    };
    let (top, bottom) = (corner(row.checked_sub(1)), corner(row.checked_add(1)));
    [top, top, bottom, bottom]
}

/// The name with its sign before it and its marks after it.
fn names(
    app: &App,
    panel: &Panel,
    id: u32,
    item: &Item<'_>,
    width: f32,
    inks: maia_ui::Inks,
) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let high = look.row();
    let opens = tab
        .is_tree()
        .then(|| arrow(app, panel, id, item, high, inks.more));
    let below = if tab.is_tree() {
        f32::from(item.depth()) * level(look) + boxes::room(app, tab)
    } else {
        0.0
    };
    let within = (!tab.is_tree() && item.depth() > 0).then(|| {
        // The sign keeps it apart from a name that has spaces in it.
        let folder = format!("› {}", shown(item.folder()));
        line(folder, style::META, inks.more)
            .truncate_head()
            .shrink()
            .min_w(0.0)
            .ml(8.0)
    });
    let marks = tags(app, tab, id, false, inks.more);
    rune::row()
        .size(width, high)
        .shrink()
        .items_center()
        .pl(below)
        .children(opens)
        .child(named(app, panel.id, tab, (id, item), high, inks))
        .children(within)
        .children(crate::find::found_line(tab, id, inks))
        .child(rune::row().gap(3.0).pl(8.0).items_center().children(marks))
        .child(rune::el().grow(1.0))
        .children(crate::git::at_end(look, tab, id))
}

/// The arrow that opens a folder in the tree, or the room of one.
fn arrow(app: &App, panel: &Panel, id: u32, item: &Item<'_>, high: f32, ink: rune::Color) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let place = rune::row().size(arrow_room(look), high).center();
    if !item.is_folder() || item.is_broken() {
        return place;
    }
    let Some(path) = tab.path_of(id) else {
        return place;
    };
    let open = tab.open.contains(&path);
    let (panel, is_mac) = (panel.id, look.is_mac());
    // It is hit a little beyond its room there, which is narrow.
    let place = if is_mac {
        place.w(MAC_ARROW + 8.0).mx(-4.0)
    } else {
        place
    };
    place
        .key("arrow")
        .role("button")
        .label(if open { "Close" } else { "Open" })
        .expanded(open)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // With Shift all that is below it goes along, and in Finder's way with Option.
            if tx.mods().shift || is_mac && tx.mods().alt {
                app.unfold_all(panel, &path, !open);
            } else {
                app.unfold(panel, &path, !open);
            }
        })
        .child(if look.is_mac() {
            let sign = if open {
                &icons::CHEVRON_DOWN_BOLD
            } else {
                &icons::CHEVRON_RIGHT_BOLD
            };
            rune::icon(sign, 11.0).color(ink)
        } else {
            rune::icon(chevron(open), 13.0).color(look.colors.faint)
        })
}

/// The tags of an item: a dot for each colour, and the words when there is a column for them.
fn tags(app: &App, tab: &Tab, id: u32, words: bool, ink: rune::Color) -> Vec<El> {
    let Some(path) = tab.path_of(id) else {
        return Vec::new();
    };
    let Some(tags) = app.engines.tags.of(&path) else {
        return Vec::new();
    };
    let mut marks = super::label_dots(app, &path);
    if words {
        let names: Vec<&str> = tags
            .iter()
            .filter(|tag| maia_fs::tags::label(tag).is_none())
            .map(String::as_str)
            .collect();
        if !names.is_empty() {
            marks.push(line(names.join(", "), style::META, ink).truncate());
        }
    }
    marks
}

/// How much of the folder an item takes, or how full a drive is.
fn usage(app: &App, tab: &Tab, id: u32, ink: rune::Color) -> Option<El> {
    use maia_fs::facts::Facts;
    let c = &app.look.colors;
    if tab.shows_drives() {
        return app.room_of_drive(tab, id, ink);
    }
    let path = tab.path_of(id)?;
    let facts = &app.engines.knowledge;
    let own = tab
        .item(id)
        .filter(|item| !item.is_folder())
        .map(|item| item.size());
    let bytes = own.or_else(|| Some(facts.total(&|| path.clone())?.size))?;
    let all = facts.total(&|| tab.listing.root().to_path_buf())?.size;
    Some(maia_ui::meter(&app.look, share(bytes, all), c.accent))
}

fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0) as f32
    }
}
