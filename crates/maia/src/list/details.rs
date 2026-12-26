//! Items as rows with columns, and as a tree in which folders open.

use std::sync::Arc;

use maia_config::Command;
use maia_fs::listing::Item;
use maia_fs::look::Column;
use maia_fs::view::{Row, View};
use maia_ui::{IconButton, Look, dot, icons, line, style};
use rune::{Align, Cursor, Drag, El, Phase, ScrollSpec, Transition, Tx};

use super::{
    Flow, Laid, ROW, Sizes, Ways, boxes, cells, glide::glides, handled, heading, item_key,
    keeps_place, sign_of, tells_what_is_seen,
};
use crate::app::App;
use crate::panel::Panel;
use crate::panels::Id;
use crate::place;
use crate::tab::Tab;

/// Between the edge of the sheet and the rows, and inside a row at its ends.
const EDGE: f32 = 6.0;
const INSIDE: f32 = 10.0;
/// Between the sign and the name, and one level of the tree.
const APART: f32 = 8.0;
const LEVEL: f32 = 18.0;
/// The width of the arrow that opens a folder: enough to hit it.
const ARROW: f32 = 24.0;

pub(super) fn lay(view: &View, look: &Look) -> Laid {
    /// A row is hit wherever it is, also where its columns go on beyond the panel.
    const WHOLE_ROW: f32 = 100_000.0;
    let high = look.row();
    let sizes = Sizes {
        wide: WHOLE_ROW,
        high,
        head: high,
        across: 1,
    };
    Laid {
        flow: Flow::new(view, sizes),
        sizes,
        along: false,
        inset: [2.0, 0.0],
    }
}

/// The rows of `panel` under their titles.
pub(super) fn details(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let trash = app.engines.around.trash.join("files");
    let columns = cells::shown_columns(tab, &trash);
    let names = if tab.is_tree() && !tab.open.is_empty() {
        cells::NAMES_IN_TREE
    } else {
        cells::NAMES
    };
    let columns = cells::fit(columns, room[0] - (EDGE + INSIDE) * 2.0, names);
    let wide = columns.iter().map(|(_, width)| width).sum::<f32>() + (EDGE + INSIDE) * 2.0;
    // Halves of points add up to a little more than there is.
    let is_wider = wide > room[0] + 0.5;
    let wide = if is_wider { wide } else { room[0] };
    let head = cells::head(look);
    let high = look.row();
    let count = tab.view.rows();
    let (view, tab_id) = (Arc::clone(&tab.view), tab.id);
    let columns: Arc<[(Column, f32)]> = columns.into();
    let titles = titles(app, tab, id, &columns, [wide, head], is_wider);
    let beyond = if app.settings.scroll_beyond {
        room[1] * 0.5
    } else {
        8.0
    };
    let rows = rune::col()
        .key("rows")
        .w(wide)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            count,
            high,
            move |_: &App, row| match view.row(row) {
                Some(Row::Item(item)) => item_key(item).into(),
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
                    Some(Row::Group(at)) => app.seek(rune::row().h(high).px(EDGE).child(heading(
                        &app.look,
                        id,
                        panel.tab(),
                        at,
                        high,
                    ))),
                    None => rune::el().h(high),
                }
            },
        )
        .virtual_rows_version((tab_id, tab.version, app.learned, app.presses.asked))
        .virtual_row_heights(move |_: &App, _| high);
    let laid = Arc::new(lay(&tab.view, look));
    let rows = tells_what_is_seen(rows, id, tab_id, &laid);
    let list = rune::col()
        .size(room[0], (room[1] - head).max(0.0))
        .scroll(ScrollSpec::default())
        .pt(2.0)
        .pb(beyond)
        .child(rows);
    let (list, ways) = if is_wider {
        (list.scroll_xy(), Ways::Both)
    } else {
        (list, Ways::Down)
    };
    let list =
        super::band::starts(list, id).on_background_press(move |app: &mut App, tx: &mut Tx| {
            app.blank_pressed(id, tx);
        });
    rune::col()
        .size(room[0], room[1])
        .child(titles)
        .child(keeps_place(look, list, id, tab, ways))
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
    let c = &look.colors;
    let boxes = app.settings.selection_boxes;
    let cells = columns.iter().map(|&(column, width)| {
        let ordered = cells::is_ordered_by(tab, column);
        let ends = column.is_number();
        let arrow = ordered.then(|| {
            let sign = if tab.settings.desc {
                &icons::ARROW_DOWN
            } else {
                &icons::ARROW_UP
            };
            rune::icon(sign, 11.0).color(c.quiet)
        });
        let ink = if ordered { c.ink } else { c.quiet };
        let title = if column == Column::Usage && place::is_computer(&tab.path) {
            "Space"
        } else {
            column.title()
        };
        let label = format!("Sort by {title}");
        let title = line(title, style::META, ink);
        let types = column == Column::Type && !place::is_computer(&tab.path);
        let types = types.then(|| funnel(look, panel, !tab.settings.only_types.is_empty()));
        let name = column == Column::Name;
        let all = (name && boxes).then(|| boxes::for_all(look, tab, panel));
        let mut cell = rune::row()
            .key(format!("title/{column:?}"))
            .size(width, high - 6.0)
            .shrink()
            .gap(4.0)
            .px(if name { 0.0 } else { INSIDE })
            .items_center()
            .radius(look.corner(style::TINY))
            .hover_group()
            .label(label)
            .children(all);
        cell = if ends {
            cell.justify_end().children(arrow).child(title)
        } else {
            cell.child(title).children(arrow).children(types)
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
    });
    let grips = grips(look, panel, columns, high, is_wider);
    let line = rune::row()
        .size(wide, high)
        .px(EDGE + INSIDE)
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
        .child(
            rune::el()
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .fill(c.line),
        )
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
fn grips(look: &Look, panel: Id, columns: &[(Column, f32)], high: f32, is_wider: bool) -> Vec<El> {
    let c = &look.colors;
    let mut grips = Vec::new();
    let mut x = EDGE + INSIDE;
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
        let mark = rune::el().size(1.0, (high - 16.0).max(8.0)).fill(c.line);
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
    let active = app.panels.active() == panel.id;
    let dim = tab.is_faint(id) || app.is_cut(tab, id);
    // Rows next to each other that are chosen are one piece.
    let beside = |row: Option<usize>| match row.and_then(|row| tab.view.row(row)) {
        Some(Row::Item(id)) => tab.choice.marks.has(id),
        _ => false,
    };
    let round = look.corner(style::CONTROL);
    let top = if beside(row.checked_sub(1)) {
        0.0
    } else {
        round
    };
    let bottom = if beside(row.checked_add(1)) {
        0.0
    } else {
        round
    };
    let (ink, quiet) = if chosen {
        (c.on_selected, c.quiet_on_selected)
    } else {
        (c.ink, c.quiet)
    };
    let cells = columns.iter().map(|&(column, width)| {
        if column == Column::Name {
            return names(app, panel, id, &item, width, ink);
        }
        let cell = rune::row()
            .size(width, high)
            .shrink()
            .px(INSIDE)
            .items_center();
        match column {
            Column::Tags => cell.gap(6.0).children(tags(app, tab, id, true, quiet)),
            Column::Usage => cell.children(usage(app, tab, id, quiet)),
            _ => {
                let text = cells::say(app, tab, id, &item, column);
                let text = line(text, style::META, quiet).truncate();
                if column.is_number() {
                    cell.justify_end().child(text.align(Align::End))
                } else {
                    cell.child(text)
                }
            }
        }
    });
    let mut body = rune::row()
        .key(item_key(id))
        .h(high)
        .w_full()
        .px(INSIDE)
        .items_center()
        .role("row")
        .label(item.text())
        .a11y_selected(chosen)
        .transition(Transition::none())
        .children(cells);
    body = if chosen {
        let ground = if active {
            c.selected
        } else {
            c.selected.alpha(c.selected.a * 0.6)
        };
        body.fill(ground).corners([top, top, bottom, bottom])
    } else {
        let body = body.radius(round).hover_fill(c.hover);
        if app.settings.alt_rows && row % 2 == 1 {
            body.fill(c.stripe)
        } else {
            body
        }
    };
    if active && tab.choice.shows_cursor(&tab.view, id) {
        body = body.border(1.0, c.cursor);
    }
    if dim {
        body = body.opacity(0.5);
    }
    let body = crate::files::lands_on_item(app, tab, id, &item, body);
    let body = handled(app, panel.id, tab, id, body, chosen);
    let row = rune::row().h(high).w_full().px(EDGE).child(body);
    glides(tab, id, row)
}

/// The name with its sign before it and its marks after it.
fn names(app: &App, panel: &Panel, id: u32, item: &Item<'_>, width: f32, ink: rune::Color) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let c = &look.colors;
    let quiet = if tab.choice.marks.has(id) {
        c.quiet_on_selected
    } else {
        c.quiet
    };
    let high = look.row();
    let boxed = app.settings.selection_boxes;
    let boxed = boxed.then(|| boxes::of(look, tab, panel.id, id, item, high));
    let opens = tab.is_tree().then(|| arrow(app, panel, id, item, high));
    let below = if tab.is_tree() {
        f32::from(item.depth()) * LEVEL
    } else {
        0.0
    };
    let name = super::name_text(app, tab, item, style::TEXT, ink).truncate_middle();
    let name = app.rename_field(tab, id).unwrap_or(name);
    let within = (!tab.is_tree() && item.depth() > 0).then(|| {
        let folder = item.folder().display().to_string();
        line(folder, style::META, c.faint)
            .truncate_head()
            .shrink()
            .min_w(0.0)
            .ml(4.0)
    });
    let link = item.is_link().then(|| {
        let ink = if item.is_broken() { c.danger } else { c.faint };
        rune::icon(&icons::ARROW_UP_RIGHT, 11.0).color(ink)
    });
    let path = tab.path_of(id).unwrap_or_default();
    let pinned = app.rules.pinned.contains(&path);
    let pin = pinned.then(|| rune::icon(&icons::PIN, 11.0).color(c.faint));
    // A dot after what was opened lately.
    let recent = app.settings.highlight_recents && !pinned && app.saved.recents.contains(&path);
    let recent = recent.then(|| dot(c.accent_text, 5.0));
    let marks = tags(app, tab, id, false, c.quiet);
    // The words carry the item when they are dragged, the empty rest of the row does not.
    let grip = rune::row()
        .key("name")
        .h(high)
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(APART)
        .child(sign_of(app, tab, id, item, ROW))
        .child(name.shrink().min_w(0.0))
        .children(link)
        .children(pin)
        .children(recent.map(|dot| dot.key("recent")));
    rune::row()
        .size(width, high)
        .shrink()
        .items_center()
        .pl(below)
        .children(boxed)
        .children(opens)
        .child(handled(app, panel.id, tab, id, grip, true))
        .children(within)
        .children(crate::find::found_line(app, tab, id, quiet))
        .child(rune::row().gap(3.0).pl(8.0).items_center().children(marks))
        .child(rune::el().grow(1.0))
        .children(crate::git::at_end(look, tab, id))
}

/// The arrow that opens a folder in the tree, or the room of one.
fn arrow(app: &App, panel: &Panel, id: u32, item: &Item<'_>, high: f32) -> El {
    let (look, tab) = (&app.look, panel.tab());
    let place = rune::row().size(ARROW, high).center();
    if !item.is_folder() || item.is_broken() {
        return place;
    }
    let Some(path) = tab.path_of(id) else {
        return place;
    };
    let open = tab.open.contains(&path);
    let sign = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let panel = panel.id;
    place
        .key("arrow")
        .role("button")
        .label(if open { "Close" } else { "Open" })
        .expanded(open)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            // With Shift all that is below it goes along.
            if tx.mods().shift {
                app.unfold_all(panel, &path, !open);
            } else {
                app.unfold(panel, &path, !open);
            }
        })
        .child(rune::icon(sign, 13.0).color(look.colors.faint))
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
    if place::is_computer(&tab.path) {
        return app.room_of_drive(tab, id, ink);
    }
    let path = tab.path_of(id)?;
    let facts = &app.engines.knowledge;
    let own = tab
        .item(id)
        .filter(|item| !item.is_folder())
        .map(|item| item.size());
    let bytes = own.or_else(|| Some(facts.total(&|| path.clone())?.size))?;
    let all = facts.total(&|| tab.path.clone())?.size;
    Some(maia_ui::meter(&app.look, share(bytes, all), c.accent))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "it is drawn a hundred points wide"
)]
fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0) as f32
    }
}
