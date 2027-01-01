//! Items as rows with columns, and as a tree in which folders open.

use std::sync::Arc;

use maia_base::names::shown;
use maia_config::Command;
use maia_fs::listing::Item;
use maia_fs::look::Column;
use maia_fs::view::{Row, View};
use maia_ui::{IconButton, Look, chevron, icons, line, style};
use rune::{Align, Cursor, Drag, El, Phase, ScrollSpec, Tx};

use super::named::{apart, named, sign_side};
use super::{
    Flow, Keys, Laid, ROW, Sizes, Ways, boxes, cells, handled, heading, heading_high, item_key,
    keeps_place, tells_what_is_seen,
};
use crate::app::App;
use crate::manner;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// Between the edge of the sheet and the rows, and inside a row at its ends.
const EDGE: f32 = 6.0;
const INSIDE: f32 = 10.0;
/// The same in the style of macOS, as Finder has them, and the corner of its rows. A row begins with
/// the room for the arrow that opens a folder, which only the tree has here.
const MAC_EDGE: f32 = 10.0;
const MAC_END: f32 = 8.0;
const MAC_ARROW: f32 = 16.0;
pub(super) const MAC_CORNER: f32 = 7.0;
/// Where the line between two chosen rows begins and ends, from the sides of the rows.
const MAC_LINE_FROM: f32 = 30.0;
const MAC_LINE_TO: f32 = 6.0;
/// How high the line between two titles is.
const MAC_LINE: f32 = 19.0;
/// Between the box of the arrow that says the order and the line after it.
const MAC_ARROW_END: f32 = 4.75;

/// The room at the ends of the rows.
#[derive(Clone, Copy)]
struct Ends {
    /// Between the edge of the list and the rows.
    edge: f32,
    /// Inside a row, before its name and after its last column.
    start: f32,
    end: f32,
}

impl Ends {
    fn of(look: &Look, tab: &Tab) -> Self {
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
    const fn first(self) -> f32 {
        self.edge + self.start
    }

    /// What is taken from the columns at both ends.
    const fn all(self) -> f32 {
        self.first() + self.end + self.edge
    }
}

/// Before and after what stands in a column, from its one line to the next.
fn beside(look: &Look) -> [f32; 2] {
    if look.is_mac() {
        [7.5, 6.5]
    } else {
        [INSIDE; 2]
    }
}

/// The type of what stands in a column besides the name, and of the titles.
fn types(look: &Look) -> [rune::TextStyle; 2] {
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
    let mut columns = cells::shown_columns(tab, &app.engines.around.bin);
    if look.is_windows() && !app.engines.knowledge.adds_up_in(&tab.path) {
        cells::drop_counts(&mut columns, tab);
    }
    let names = if tab.is_tree() && !tab.open.is_empty() {
        cells::NAMES_IN_TREE
    } else {
        cells::NAMES
    };
    let ends = Ends::of(look, tab).all();
    let columns = cells::fit(columns, room[0] - ends, names, |column| {
        cells::is_ordered_by(tab, column) || (column == Column::Size && !tab.shows_drives())
    });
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
    let rows = tells_what_is_seen(rows(app, panel, columns, wide, &laid), id, tab.id, &laid);
    let left = below[1] - above(look) - laid.flow.height() as f32;
    let empty = (look.is_mac() && left > beyond && manner::has_stripes(&app.settings))
        .then(|| empty_rows(look, &tab.view, laid.flow.lines(), [wide, left]));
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

/// Every row of the list, `wide` points wide; only those that are seen are made.
fn rows(
    app: &App,
    panel: &Panel,
    columns: Arc<[(Column, f32)]>,
    wide: f32,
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
                    Some(Row::Item(item)) => app.seek(item_row(app, panel, item, row, &columns)),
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

/// The stripes go on in the `room` below the last of so many `lines`, as in Finder.
fn empty_rows(look: &Look, view: &View, lines: usize, room: [f32; 2]) -> El {
    let high = look.row();
    let count = (room[1] / high).ceil().max(0.0) as usize;
    let stripes = (0..count)
        .filter(|at| is_striped(look, view, lines + at))
        .map(|at| {
            let top = at as f32 * high;
            rune::el()
                .pin(Some(MAC_EDGE), Some(top), Some(MAC_EDGE), None)
                .h(high)
                .radius(look.corner(MAC_CORNER))
                .continuous_corners()
                .fill(look.colors.stripe)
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

/// The line of titles: a press orders by one, a drag at its end makes it wider. When they are
/// wider than the panel they move with the rows.
fn titles(
    app: &App,
    tab: &Tab,
    panel: Id,
    columns: &[(Column, f32)],
    [wide, high]: [f32; 2],
    is_wider: bool,
) -> El {
    let look = &app.look;
    let cells = columns.iter();
    // In the style of macOS a title is pressed anywhere in the line.
    let room = if look.is_mac() { high } else { high - 6.0 };
    let cells = cells.map(|&(column, width)| title(app, tab, panel, column, [width, room]));
    let ends = Ends::of(look, tab);
    let grips = grips(look, panel, columns, [ends.first(), high], is_wider);
    let line = rune::row()
        .size(wide, high)
        .pl(ends.first())
        .pr(ends.end + ends.edge)
        .items_center()
        .children(cells)
        .children(grips);
    let line = if is_wider {
        line.live_offset(&tab.across)
    } else {
        line
    };
    rune::row()
        .key("titles")
        .h(high)
        .w_full()
        .clip_soft(0.0)
        .child(line)
        // The bar above it has a line already, and in the manner of Windows one is enough.
        .children(look.is_mac().then(|| crate::chrome::mac_rule(look, true)))
        .children((look.style == maia_ui::Style::Own).then(|| {
            rune::el()
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(look.hair())
                .fill(look.colors.line)
        }))
}

/// How the list is ordered, as the title of the column says it: an arrow beside the words, or in
/// the manner of Windows a small one above them in the middle.
fn order_sign(look: &Look, is_down: bool) -> El {
    let c = &look.colors;
    if look.is_mac() {
        let sign = if is_down {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_UP
        };
        return rune::icon(sign, 15.0).color(c.quiet);
    }
    if !look.is_windows() {
        let sign = if is_down {
            &icons::ARROW_DOWN
        } else {
            &icons::ARROW_UP
        };
        return rune::icon(sign, 11.0).color(c.quiet);
    }
    let sign = if is_down {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_UP
    };
    rune::row()
        .pin(Some(0.0), Some(-2.0), Some(0.0), None)
        .justify_center()
        .inert()
        .child(rune::icon(sign, 9.0).color(c.quiet))
}

/// The title of `column`, with an arrow when the list is ordered by it.
fn title(app: &App, tab: &Tab, panel: Id, column: Column, [wide, high]: [f32; 2]) -> El {
    let look = &app.look;
    let c = &look.colors;
    let is_mac = look.is_mac();
    let ordered = cells::is_ordered_by(tab, column)
        && (!is_mac || column.sort_key() == Some(tab.settings.sort));
    // What the list is only grouped by has no order of its own to show where there is one place for
    // that.
    let is_sorted = column.sort_key() == Some(tab.settings.sort);
    let arrow =
        (ordered && (is_sorted || !look.is_windows())).then(|| order_sign(look, tab.settings.desc));
    let is_computer = tab.shows_drives();
    let name = if column == Column::Usage && is_computer {
        "Space"
    } else {
        column.title()
    };
    // In the manner of Windows the arrow says it by itself.
    let is_strong = ordered && !look.is_windows();
    let font = types(look)[1];
    let font = if is_strong && look.is_mac() {
        rune::TextStyle::new(11.0, 700.0).lh(14.0)
    } else {
        font
    };
    let words = line(name, font, if is_strong { c.ink } else { c.quiet });
    let cell = rune::row()
        .key(format!("title/{column:?}"))
        .size(wide, high)
        .shrink()
        .items_center()
        .radius(look.corner(style::TINY))
        .hover_group()
        .label(format!("Sort by {name}"));
    let cell = if column == Column::Name {
        // It is over the names, with the box of all over the signs.
        let before = if tab.is_tree() { arrow_room(look) } else { 0.0 };
        let all = boxes::for_all(app, tab, panel);
        if look.is_windows() {
            // It begins where the signs do, and what lies under it goes as far beyond as under
            // the others.
            let room = boxes::room(app, tab);
            let all = (room > 0.0).then(|| rune::row().size(room, ROW).children(all));
            cell.w(wide + INSIDE)
                .ml(-INSIDE)
                .pl(INSIDE)
                .children(all)
                .child(rune::el().w(before))
        } else {
            let side = sign_side(look);
            let all = rune::row().size(side, side).children(all);
            let cell = cell.gap(apart(look)).pl(before).child(all);
            if look.is_mac() {
                cell.pr(MAC_ARROW_END)
            } else {
                cell
            }
        }
    } else {
        let [before, after] = beside(look);
        cell.gap(4.0).pl(before).pr(after)
    };
    let types = column == Column::Type && !is_computer;
    let types = types.then(|| funnel(look, panel, !tab.settings.only_types.is_empty()));
    // The titles of Finder all begin at the left.
    let cell = if column.is_number() && !look.is_mac() {
        cell.justify_end().children(arrow).child(words)
    } else {
        // In the style of macOS the arrow is at the far end.
        let far = (look.is_mac() && arrow.is_some()).then(|| rune::el().grow(1.0));
        cell.child(words)
            .children(far)
            .children(arrow)
            .children(types)
    };
    let Some(key) = column.sort_key() else {
        return cell;
    };
    look.answers(cell.role("button"), None)
        .on_press(move |app: &mut App, _: &mut Tx| {
            if let Some(tab) = app.tab_of_mut(panel) {
                tab.sort_by(key, None);
            }
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.columns_menu(panel, tx))
}

/// The button in the title of the types that chooses which of them are listed. While some are left
/// out it is always there and lit, as nothing else in the list says so.
fn funnel(look: &Look, panel: Id, some: bool) -> El {
    let button = IconButton::new(look, "funnel", &icons::FUNNEL, "Filter by type")
        .size(24.0)
        .ink(if some {
            look.colors.accent_text
        } else {
            look.colors.quiet
        })
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(panel);
            app.run(Command::TypesFilter, tx);
        })
        .el();
    if some {
        button
    } else {
        button.group_opacity(0.0, 1.0)
    }
}

/// What is taken hold of to make a column wider: at its left end for all right of the names, as
/// long as those give the room. Once the columns are wider than the panel, always at the right.
fn grips(
    look: &Look,
    panel: Id,
    columns: &[(Column, f32)],
    [first, high]: [f32; 2],
    is_wider: bool,
) -> Vec<El> {
    let c = &look.colors;
    let mut grips = Vec::new();
    let mut x = first;
    let names = columns
        .iter()
        .position(|(column, _)| *column == Column::Name)
        .unwrap_or(0);
    for (at, &(column, width)) in columns.iter().enumerate() {
        // The line between two columns belongs to the one that is not the names.
        let (line, grows_left) = if at > names && !is_wider {
            (x, true)
        } else {
            (x + width, false)
        };
        x += width;
        let mark = if look.is_mac() {
            // A line as high as Finder has it, a little above the middle.
            rune::el().size(1.0, MAC_LINE).mb(1.0)
        } else {
            rune::el().size(look.hair(), (high - 16.0).max(8.0))
        };
        let mark = mark.fill(c.line);
        // In the manner of Windows they are seen where the pointer is.
        let mark = if look.is_windows() && column != Column::Name {
            mark.group_opacity(0.0, 1.0)
        } else {
            mark
        };
        if column == Column::Name {
            // Names have what is left, and an end that can be seen where nothing else marks it.
            if is_wider {
                grips.push(mark.pin(Some(line - 0.5), Some(8.0), None, None));
            }
            continue;
        }
        grips.push(
            rune::row()
                .key(format!("grip/{column:?}"))
                .pin(Some(line - 4.0), Some(0.0), None, None)
                .size(8.0, high)
                .center()
                .cursor(Cursor::ResizeColumn)
                .hover_group()
                .on_double_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(tab) = app.tab_of_mut(panel) {
                        tab.set_column(column, column.starting_width());
                    }
                })
                .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
                    if drag.phase == Phase::Down {
                        // Below zero for one that grows to the left: the list can become too
                        // wide on the way, and the hand still goes where it went.
                        drag.data = if grows_left { -width } else { width };
                        return;
                    }
                    let by = if drag.cancelled() { 0.0 } else { drag.dx };
                    let wide = (drag.data + by) * drag.data.signum();
                    if let Some(tab) = app.tab_of_mut(panel) {
                        tab.set_column(column, wide.clamp(48.0, 900.0).round());
                    }
                })
                .child(mark.group_fill(c.accent)),
        );
    }
    grips
}

/// The row of the item `id`.
fn item_row(app: &App, panel: &Panel, id: u32, row: usize, columns: &[(Column, f32)]) -> El {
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
                let room = cells::room_for_date(width);
                let mut text = cells::say_in(app, tab, id, &item, (column, room));
                if look.is_mac() && column == Column::Size && text.is_empty() {
                    // As Finder says that it does not say it.
                    text.push_str("--");
                }
                let text = line(text, types(look)[0], inks.more).truncate();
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
        if manner::has_stripes(&app.settings) && is_striped(look, &tab.view, row) {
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
            rune::icon(chevron(open), 17.0).color(ink)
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
