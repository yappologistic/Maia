//! How the columns are drawn.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_fs::view::{Row, View};
use maia_ui::{Look, icons, style, words};
use rune::{Align, Color, Current, El, ScrollPos, ScrollSpec, Tx};

use super::{Strip, column_key, strip_key};
use crate::app::App;
use crate::files::{self, Target};
use crate::finder::How;
use crate::inspect::sign_of;
use crate::list::named::{marked_name, named, sign_side};
use crate::list::{self, Keys, Laid, Nothing, band, details, item_key};
use crate::panel::Panel;
use crate::panels::Id;
use crate::pointer::Carried;
use crate::tab::{Moment, Tab, Trouble};

/// Between the edge of a column and its rows, and inside a row at its ends.
const EDGE: f32 = 6.0;
const INSIDE: f32 = 8.0;

/// The same in the style of macOS, as in Finder, with how high a row is and what is above the first.
/// Its rows are higher than those of a list with titles.
const MAC_EDGE: f32 = 10.0;
const MAC_INSIDE: [f32; 2] = [6.0, 3.0];
const MAC_ROW: f32 = 22.0;
const MAC_ABOVE: f32 = 5.0;

/// How the rows of a column lie.
pub fn lay(view: &View, look: &Look) -> Laid {
    if look.is_mac() {
        {
            let high = row_high(look);
            details::lay_rows(view, high, [high; 2], MAC_ABOVE)
        }
    } else {
        details::lay(view, look)
    }
}

/// How high a row of a column is.
fn row_high(look: &Look) -> f32 {
    if look.is_mac() {
        (MAC_ROW * look.room).round()
    } else {
        look.row()
    }
}

/// A row, `high` points high, in its place in the column.
fn placed(look: &Look, body: El, high: f32) -> El {
    let edge = if look.is_mac() { MAC_EDGE } else { EDGE };
    rune::row()
        .h(high)
        .w_full()
        .items_center()
        .px(edge)
        .child(body)
}

/// What the ground of a row is as large as. Those of macOS touch each other.
fn ground(look: &Look, high: f32) -> El {
    if look.is_mac() {
        let [start, end] = MAC_INSIDE;
        rune::row().h(high).w_full().pl(start).pr(end)
    } else {
        rune::row().h(high - 1.0).w_full().px(INSIDE)
    }
}

/// The line between two columns. In the dark that of macOS is darker than the columns.
fn between(look: &Look) -> Color {
    let c = &look.colors;
    if look.is_mac() && c.dark && !c.strong {
        Color::BLACK
    } else {
        c.line
    }
}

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
            .child(
                rune::el()
                    .size(app.look.hair(), room[1])
                    .fill(between(&app.look)),
            )
    };
    let size = [wide - 1.0, room[1]];
    let under = panel.under(&app.look);
    let beside = |path: &PathBuf| {
        let body = match strip.side(path) {
            Some((side, leads)) => side_column(app, panel.id, number, side, leads, (size, under)),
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
    keys: Keys,
    find: impl for<'a> Fn(&'a App) -> Option<&'a Tab> + 'static,
    draw: impl Fn(&App, &Tab, Row, f32) -> El + 'static,
) -> El {
    let high = row_high(&app.look);
    let view = Arc::clone(&tab.view);
    rune::col()
        .key("rows")
        .w_full()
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
                let drawn =
                    find(app).and_then(|tab| Some(draw(app, tab, tab.view.row(row)?, high)));
                drawn.unwrap_or_else(|| rune::el().h(high))
            },
        )
        .virtual_rows_version((tab.id, tab.version, app.learned, app.input.by_keys))
        .virtual_row_heights(move |_: &App, _| high)
}

/// The column of the folder that the tab is in.
fn own_column(app: &App, panel: &Panel, [wide, high]: [f32; 2]) -> El {
    let (look, tab, id) = (&app.look, panel.tab(), panel.id);
    let (number, under) = (tab.id, panel.under(look));
    if let Some(why) = short_word(app, tab).or_else(|| list::nothing(app, panel)) {
        let why = rune::col()
            .key(list::key(tab))
            .size(wide, high)
            .pt(under)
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
        Keys::of(tab),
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
        .pt(laid.inset[0] + under)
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
        .underway
        .band
        .as_ref()
        .filter(|band| band.panel == id)
        .map(|band| band.draw(look, tab));
    let body = rune::el()
        .size(wide, high)
        .clip_soft(0.0)
        .child(list::keeps_place(look, seen, panel, list::Ways::Down))
        .children(bands);
    files::lands_in_list(app, id, tab, body)
}

/// Why a column has nothing in it, in a few words: it is too narrow for more.
fn short_word(app: &App, tab: &Tab) -> Option<El> {
    let what = match &tab.trouble {
        Some(Trouble::Said(why)) => why.clone(),
        _ => Nothing::of(app, tab)?.title,
    };
    let ink = app.look.colors.quiet;
    let word = words(what, style::META, ink).align(Align::Center).w_full();
    Some(rune::col().w_full().px(16.0).pt(24.0).child(word))
}

/// What comes after the words of a row: its labels, its mark, and the arrow that says that there is
/// more to the right.
/// `quiet` is the ink of what stands at the end of this row.
fn after(app: &App, tab: &Tab, id: u32, item: &Item<'_>, quiet: Color) -> Vec<El> {
    let look = &app.look;
    let ink = if look.is_mac() {
        quiet
    } else {
        look.colors.faint
    };
    let mut after = list::label_dots(app, &tab.path_of(id).unwrap_or_default());
    after.push(rune::el().grow(1.0));
    after.extend(crate::git::at_end(look, tab, id));
    if item.is_folder() && !item.is_broken() || item.kind() == Kind::Archive {
        let (sign, size) = if look.is_mac() {
            (&icons::CHEVRON_RIGHT_MEDIUM, 8.5)
        } else {
            (&icons::CHEVRON_RIGHT, 13.0)
        };
        after.push(rune::icon(sign, size).color(ink));
    }
    after
}

/// A row of the folder that the tab is in.
fn own_row(app: &App, panel: &Panel, id: u32, high: f32) -> El {
    let tab = panel.tab();
    let Some(item) = tab.item(id) else {
        return rune::el().h(high);
    };
    let look = &app.look;
    let chosen = tab.choice.marks.has(id);
    let inks = list::inks_of(look, chosen, app.list_has_keys(panel.id));
    let body = ground(look, high)
        .key(item_key(tab, id))
        .items_center()
        .hover_group_pointer()
        .child(named(app, panel.id, tab, (id, &item), high, inks))
        .children(after(app, tab, id, &item, inks.more));
    let body = list::dressed(app, panel, id, &item, body);
    let body = list::handled(panel.id, id, body, chosen && !app.has_band(panel.id));
    placed(look, body, high)
}

/// The column of a folder beside the one that the tab is in.
fn side_column(
    app: &App,
    panel: Id,
    number: u64,
    side: &Tab,
    leads: Option<u32>,
    ([wide, high], under): ([f32; 2], f32),
) -> El {
    let path = side.path.clone();
    let key = column_key(number, &path);
    let (go, asked, seen) = (path.clone(), path.clone(), path.clone());
    let body = if let Some(word) = short_word(app, side) {
        rune::col().size(wide, high).pt(under).child(word)
    } else {
        let found = path.clone();
        let keys = Keys::beside(number, side);
        let rows = rows(
            app,
            side,
            keys,
            move |app| Some(app.strip_of(number)?.side(&found)?.0),
            move |app, side, row, high| match row {
                Row::Item(id) => {
                    let key = keys.key(id);
                    side_row(app, panel, side, (id, key), leads == Some(id), high)
                }
                Row::Group(_) => rune::el().h(high),
            },
        );
        // Which of them leads on is drawn too.
        let rows = rows.virtual_rows_version((side.id, side.version, app.learned, leads));
        rune::col()
            .size(wide, high)
            .scroll(ScrollSpec::default())
            .pt(lay(&side.view, &app.look).inset[0] + under)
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
    let body = list::with_bars(&app.look, body, list::Ways::Down, under);
    let body = rune::el().size(wide, high).clip_soft(0.0).child(body);
    files::lands(app, body, Target::Folder(path))
}

/// A row of a folder beside the one that the tab is in. A press goes there with it chosen.
fn side_row(
    app: &App,
    panel: Id,
    side: &Tab,
    (id, key): (u32, String),
    leads: bool,
    high: f32,
) -> El {
    let Some((item, path)) = side.item(id).zip(side.path_of(id)) else {
        return rune::el().h(high);
    };
    let (look, c) = (&app.look, &app.look.colors);
    let sign = list::pale_sign(
        app,
        side,
        id,
        sign_of(app, side, id, &item, sign_side(look)),
    );
    let inks = c.inks(false);
    let name = marked_name(app, side, (id, &item), Some(sign), high, inks);
    let folder = item.is_folder();
    let body = ground(look, high)
        .key(key)
        .items_center()
        .radius(list::row_corner(look))
        .role("option")
        .label(item.text())
        // As the rows of the tab's own column.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        // The name takes a press by itself in the column of the tab: so that the second of two is
        // on the same thing as the first, it does here.
        .child(pressed(name, panel, &path, folder))
        .children(after(app, side, id, &item, inks.more));
    let body = if look.is_mac() {
        // The way to the folder is the grey of what is chosen without the keyboard.
        let body = body.continuous_corners();
        if leads {
            list::on_chosen(look, body, false).current(Current::True)
        } else {
            body
        }
    } else if leads {
        body.fill(c.hover).current(Current::True)
    } else {
        body.hover_fill(c.hover)
    };
    let body = list::pale_whole(app, side, id, body);
    let body = pressed(body, panel, &path, folder);
    let body = files::lands_on_item(app, side, id, &item, body);
    placed(look, body, high)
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
        .on_press(move |app: &mut App, tx: &mut Tx| app.side_pressed(panel, &press, folder, tx))
        .on_double_press(move |app: &mut App, tx: &mut Tx| {
            if app.input.clicks.is_spent() {
                return;
            }
            match app.choose_beside(panel, &again) {
                Some(id) => app.item_opened(panel, id, tx),
                None => app.open_ahead(panel, &again, folder, tx),
            }
        })
        .on_middle_press(move |app: &mut App, tx: &mut Tx| {
            if folder {
                app.open_aside(panel, aside.clone());
            } else {
                app.open_or_pick(panel, aside.clone(), tx);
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
            is_folder: folder,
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

    fn side_pressed(&mut self, panel: Id, path: &Path, folder: bool, tx: &mut Tx) {
        tx.blur();
        self.input.down = None;
        // The first of two went into a folder, and that stands beside its list now.
        if tx.press_clicks() > 0 && self.input.clicks.is_spent() {
            return;
        }
        if let Some(id) = self.choose_beside(panel, path) {
            self.item_pressed(panel, id, tx);
        } else if self.is_second_ahead(path) && tx.press_clicks() == 1 {
            self.open_ahead(panel, path, folder, tx);
        }
    }

    /// Opens what is at `path` while the list it is in is still read.
    fn open_ahead(&mut self, panel: Id, path: &Path, folder: bool, tx: &mut Tx) {
        if folder {
            self.go_as(panel, Moment::new(path.to_path_buf()), How::Here);
        } else {
            self.open_or_pick(panel, path.to_path_buf(), tx);
        }
    }
}
