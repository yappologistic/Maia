//! The line of titles over the rows of a list: what it is ordered by, and how wide each column is.

use std::rc::Rc;

use maia_config::Command;
use maia_fs::look::Column;
use maia_ui::{IconButton, Look, icons, line, style};
use rune::{Cursor, Drag, El, Phase, Tx};

use super::details::{Ends, INSIDE, arrow_room, beside, types};
use super::named::{apart, sign_side};
use super::{ROW, boxes, cells};
use crate::app::App;
use crate::panels::Id;
use crate::tab::Tab;

/// How high the line between two titles is.
const MAC_LINE: f32 = 19.0;
/// Between the box of the arrow that says the order and the line after it.
const MAC_ARROW_END: f32 = 4.75;

/// The line of titles: a press orders by one, a drag at its end makes it wider. When they are
/// wider than the panel they move with the rows.
pub(super) fn titles(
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
            &icons::CHEVRON_DOWN_MEDIUM
        } else {
            &icons::CHEVRON_UP_MEDIUM
        };
        return rune::icon(sign, 10.6).color(c.quiet);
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
        cells::title_of(look, column)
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
    // In Finder they are a point above the middle.
    let words = if is_mac { words.mb(2.0) } else { words };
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
                    let wide = cells::starting_width(&app.look, column);
                    set(app, panel, column, wide);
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
                    set(app, panel, column, wide.clamp(48.0, 900.0).round());
                })
                .child(mark.group_fill(c.accent)),
        );
    }
    grips
}

/// Makes `column` of the list in `panel` this `wide`.
fn set(app: &mut App, panel: Id, column: Column, wide: f32) {
    let look = Rc::clone(&app.look);
    if let Some(tab) = app.tab_of_mut(panel) {
        cells::change(&look, tab, |tab| tab.set_column(column, wide));
    }
}
