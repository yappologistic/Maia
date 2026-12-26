//! How the columns are drawn.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::say;
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_fs::view::Row;
use maia_ui::{icons, style, words};
use rune::{Align, Color, Current, El, ScrollPos, ScrollSpec, Transition, Tx};

use super::{Strip, column_key, strip_key};
use crate::app::App;
use crate::files::{self, Target};
use crate::inspect::{ROW, sign_of};
use crate::list::{self, band, item_key};
use crate::panel::Panel;
use crate::panels::Id;
use crate::pointer::Carried;
use crate::tab::{Moment, Tab, Trouble};

/// Between the edge of a column and its rows, and inside a row at its ends.
const EDGE: f32 = 6.0;
const INSIDE: f32 = 8.0;
/// Between the sign and the name.
const APART: f32 = 8.0;

/// The columns of `panel` in `room`.
pub fn columns(app: &App, panel: &Panel, room: [f32; 2]) -> El {
    let tab = panel.tab();
    let number = tab.id;
    let wide = app.column_width(room[0]);
    let nothing = Strip::default();
    let strip = app.strip_of(number).unwrap_or(&nothing);
    let (way, ahead) = strip.shown();
    let column = |path: &Path, body: El| {
        rune::row()
            .key(format!("place/{}", path.display()))
            .size(wide, room[1])
            .child(body)
            .child(rune::el().size(1.0, room[1]).fill(app.look.colors.line))
    };
    let size = [wide - 1.0, room[1]];
    let beside = |path: &PathBuf| {
        let body = match strip.side(path) {
            Some((side, leads)) => side_column(app, panel.id, number, side, leads, size),
            None => rune::el().size(size[0], size[1]),
        };
        column(path, body)
    };
    let strip = rune::row()
        .key(strip_key(number))
        .size(room[0], room[1])
        .scroll_x()
        .on_scroll_offset_state(move |app: &mut App, at: ScrollPos, tx: &mut Tx| {
            app.strip_moved(number, at, wide, tx);
        })
        .children(way.iter().map(beside))
        .child(column(&tab.path, own_column(app, panel, size)))
        .children(ahead.map(beside))
        .child(rune::el().size(strip.beyond(), 1.0));
    rune::el()
        .key(format!("body/{}", panel.id))
        .size(room[0], room[1])
        .child(strip)
}

/// The rows of `tab`, drawn by `draw` as far as they are seen.
fn rows(
    app: &App,
    tab: &Tab,
    find: impl for<'a> Fn(&'a App) -> Option<&'a Tab> + 'static,
    draw: impl Fn(&App, &Tab, Row, f32) -> El + 'static,
) -> El {
    let high = app.look.row();
    let view = Arc::clone(&tab.view);
    rune::col()
        .key("rows")
        .w_full()
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            tab.view.rows(),
            high,
            move |_: &App, row| match view.row(row) {
                Some(Row::Item(item)) => item_key(item).into(),
                Some(Row::Group(at)) => format!("g{at}").into(),
                None => "".into(),
            },
            move |app: &App, row| {
                let drawn =
                    find(app).and_then(|tab| Some(draw(app, tab, tab.view.row(row)?, high)));
                drawn.unwrap_or_else(|| rune::el().h(high))
            },
        )
        .virtual_rows_version((tab.id, tab.version, app.learned))
        .virtual_row_heights(move |_: &App, _| high)
}

/// The column of the folder that the tab is in.
fn own_column(app: &App, panel: &Panel, [wide, high]: [f32; 2]) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let number = tab.id;
    if let Some(why) = short_word(app, tab).or_else(|| list::nothing(app, panel)) {
        let why = rune::col()
            .key(list::key(tab))
            .size(wide, high)
            .child(why)
            .on_background_press(move |app: &mut App, tx: &mut Tx| app.blank_pressed(id, tx))
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
                app.panels.focus(id);
                app.menu_at(None, tx);
            });
        return files::lands_in_list(app, id, tab, why);
    }
    let rows = rows(
        app,
        tab,
        move |app| app.tab_of(id).filter(|tab| tab.id == number),
        move |app, tab, row, high| match (row, app.panels.get(id)) {
            (Row::Item(item), Some(panel)) => own_row(app, panel, item, high),
            (Row::Group(at), _) => rune::row()
                .h(high)
                .px(EDGE)
                .child(list::heading(&app.look, id, tab, at, high)),
            _ => rune::el().h(high),
        },
    );
    let laid = Arc::new(list::lay(tab, look, [wide, high]));
    let rows = list::tells_what_is_seen(rows, id, number, &laid);
    let beyond = if app.settings.scroll_beyond {
        high * 0.5
    } else {
        8.0
    };
    let seen = rune::col()
        .size(wide, high)
        .scroll(ScrollSpec::default())
        .pt(2.0)
        .pb(beyond)
        .child(rows);
    let seen = band::starts(seen, id)
        .on_background_press(move |app: &mut App, tx: &mut Tx| app.blank_pressed(id, tx))
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.panels.focus(id);
            app.tab_of_mut(id)
                .into_iter()
                .for_each(|tab| tab.choice.clear());
            app.choice_moved(id);
            app.menu_at(None, tx);
        });
    let bands = app
        .band
        .as_ref()
        .filter(|band| band.panel == id)
        .map(|band| band.draw(look, tab));
    let body = rune::el()
        .size(wide, high)
        .clip_soft(0.0)
        .child(list::keeps_place(look, seen, id, tab, list::Ways::Down))
        .children(bands);
    files::lands_in_list(app, id, tab, body)
}

/// A few words in a column of which nothing is listed, where there is no more to say.
fn short_word(app: &App, tab: &Tab) -> Option<El> {
    if !tab.view.items.is_empty() || !tab.view.groups.is_empty() || tab.is_busy() {
        return None;
    }
    let what = match &tab.trouble {
        Some(Trouble::Gone) => "Not there any more".to_owned(),
        Some(Trouble::Said(why)) => why.clone(),
        Some(Trouble::Locked(..)) => "Needs a password".into(),
        None if tab.view.hidden > 0 => say::count(tab.view.hidden, "hidden item", "hidden items"),
        None => "Empty".into(),
    };
    let ink = app.look.colors.quiet;
    let word = words(what, style::META, ink).align(Align::Center).w_full();
    Some(rune::col().w_full().px(16.0).pt(24.0).child(word))
}

/// What stands in a row between its ends: the sign, the name, its marks, and the arrow that says
/// that there is more to the right.
fn cells(app: &App, tab: &Tab, id: u32, item: &Item<'_>, high: f32, ink: Color) -> (El, Vec<El>) {
    let (look, c) = (&app.look, &app.look.colors);
    let name = list::name_text(app, tab, item, style::TEXT, ink).truncate_middle();
    let name = app.rename_field(tab, id).unwrap_or(name);
    let path = tab.path_of(id).unwrap_or_default();
    let link = item.is_link().then(|| {
        let ink = if item.is_broken() { c.danger } else { c.faint };
        rune::icon(&icons::ARROW_UP_RIGHT, 11.0).color(ink)
    });
    let pinned = app.rules.pinned.contains(&path);
    let pin = pinned.then(|| rune::icon(&icons::PIN, 11.0).color(c.faint));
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
        .children(pin);
    let mut after: Vec<El> = list::label_dots(app, &path);
    after.push(rune::el().grow(1.0));
    after.extend(crate::git::at_end(look, tab, id));
    let leads = item.is_folder() && !item.is_broken() || item.kind() == Kind::Archive;
    if leads {
        after.push(rune::icon(&icons::CHEVRON_RIGHT, 13.0).color(c.faint));
    }
    (grip, after)
}

/// A row of the folder that the tab is in.
fn own_row(app: &App, panel: &Panel, id: u32, high: f32) -> El {
    let tab = panel.tab();
    let Some(item) = tab.item(id) else {
        return rune::el().h(high);
    };
    let (look, c) = (&app.look, &app.look.colors);
    let chosen = tab.choice.marks.has(id);
    let ink = if chosen { c.on_selected } else { c.ink };
    let boxed = app.settings.selection_boxes;
    let boxed = boxed.then(|| list::boxes::of(look, tab, panel.id, id, &item, high));
    let (grip, after) = cells(app, tab, id, &item, high, ink);
    // The words carry the item when they are dragged, the empty rest of the row does not.
    let body = rune::row()
        .key(item_key(id))
        .h(high - 1.0)
        .w_full()
        .px(INSIDE)
        .items_center()
        .transition(Transition::none())
        .children(boxed)
        .child(list::handled(app, panel.id, tab, id, grip, true))
        .children(after);
    let body = list::dressed(app, panel, id, &item, body);
    let body = list::handled(app, panel.id, tab, id, body, chosen);
    rune::row()
        .h(high)
        .w_full()
        .items_center()
        .px(EDGE)
        .child(body)
}

/// The column of a folder beside the one that the tab is in.
fn side_column(
    app: &App,
    panel: Id,
    number: u64,
    side: &Tab,
    leads: Option<u32>,
    [wide, high]: [f32; 2],
) -> El {
    let path = side.path.clone();
    let key = column_key(number, &path);
    let (go, asked, seen) = (path.clone(), path.clone(), path.clone());
    let body = if let Some(word) = short_word(app, side) {
        rune::col().size(wide, high).child(word)
    } else {
        let found = path.clone();
        let rows = rows(
            app,
            side,
            move |app| Some(app.strip_of(number)?.side(&found)?.0),
            move |app, side, row, high| match row {
                Row::Item(id) => side_row(app, panel, side, id, leads == Some(id), high),
                Row::Group(_) => rune::el().h(high),
            },
        );
        // Which of them leads on is drawn too.
        let rows = rows.virtual_rows_version((side.id, side.version, app.learned, leads));
        rune::col()
            .size(wide, high)
            .scroll(ScrollSpec::default())
            .pt(2.0)
            .pb(8.0)
            .child(rows)
    };
    let body = body
        .key(key)
        .on_scroll_offset_state(move |app: &mut App, at: ScrollPos, tx: &mut Tx| {
            app.side_moved(number, &seen, at.offset[1]);
            tx.live_only();
        })
        .on_background_press(move |app: &mut App, _: &mut Tx| {
            app.go_beside(panel, go.clone(), None);
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.go_beside(panel, asked.clone(), None);
            app.menu_at(None, tx);
        });
    // As the column of the tab is, so that a row is the same one when the tab goes there.
    let body = list::with_bars(&app.look, body, list::Ways::Down);
    let body = rune::el().size(wide, high).clip_soft(0.0).child(body);
    files::lands(app, body, Target::Folder(path))
}

/// A row of a folder beside the one that the tab is in. A press goes there with it chosen.
fn side_row(app: &App, panel: Id, side: &Tab, id: u32, leads: bool, high: f32) -> El {
    let Some((item, path)) = side.item(id).zip(side.path_of(id)) else {
        return rune::el().h(high);
    };
    let (look, c) = (&app.look, &app.look.colors);
    let (grip, after) = cells(app, side, id, &item, high, c.ink);
    let folder = item.is_folder();
    let body = rune::row()
        .key(item_key(id))
        .h(high - 1.0)
        .w_full()
        .px(INSIDE)
        .items_center()
        .transition(Transition::none())
        .radius(look.corner(style::CONTROL))
        .role("option")
        .label(item.text())
        // As the rows of the tab's own column.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        // The name takes a press by itself in the column of the tab: so that the second of two is
        // on the same thing as the first, it does here.
        .child(pressed(grip, panel, &path, folder))
        .children(after);
    let body = if leads {
        body.fill(c.hover).current(Current::True)
    } else {
        body.hover_fill(c.hover)
    };
    let body = if side.is_faint(id) || app.is_cut(side, id) {
        body.opacity(0.5)
    } else {
        body
    };
    let body = pressed(body, panel, &path, folder);
    let body = files::lands_on_item(app, side, id, &item, body);
    rune::row()
        .h(high)
        .w_full()
        .items_center()
        .px(EDGE)
        .child(body)
}

/// `el` with what the pointer can do to the item at `path`, which stands beside the list.
fn pressed(el: El, panel: Id, path: &Path, folder: bool) -> El {
    let (press, again, aside, asked, carried): (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) = (
        path.into(),
        path.into(),
        path.into(),
        path.into(),
        path.into(),
    );
    let el = el
        .on_press(move |app: &mut App, tx: &mut Tx| app.side_pressed(panel, &press, tx))
        .on_double_press(move |app: &mut App, tx: &mut Tx| {
            // The first press made it one of the list, which may still be read.
            match app.choose_beside(panel, &again) {
                Some(id) => app.item_opened(panel, id, tx),
                None if folder => app.go(panel, Moment::new(again.clone())),
                None => app.open_files(vec![again.clone()]),
            }
        })
        .on_middle_press(move |app: &mut App, _: &mut Tx| {
            if folder {
                app.open_aside(panel, aside.clone());
            } else {
                app.open_files(vec![aside.clone()]);
            }
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            if let Some(id) = app.choose_beside(panel, &asked) {
                app.menu_at(Some(id), tx);
            }
        });
    files::carries_what(el, move |app| {
        Some(Carried {
            paths: vec![carried.clone()],
            is_real: app.tab_of(panel).is_some_and(Tab::is_real),
        })
    })
}

impl App {
    /// Goes to the folder of the item at `path`, which stands beside the list, and chooses it.
    fn choose_beside(&mut self, panel: Id, path: &Path) -> Option<u32> {
        let folder = path.parent()?.to_path_buf();
        self.go_beside(panel, folder, Some(path.to_path_buf()));
        let tab = self.tab_of(panel)?;
        tab.listing.find([path]).first().copied()
    }

    fn side_pressed(&mut self, panel: Id, path: &Path, tx: &mut Tx) {
        tx.blur();
        if let Some(id) = self.choose_beside(panel, path) {
            self.item_pressed(panel, id, tx);
        }
    }
}
