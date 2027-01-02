//! The sidebar: places, bookmarks, drives, servers, smart folders and tags.

mod rows;

use maia_config::Command;
use maia_ui::{IconButton, TextField, Whence, chevron, icons, line, style, words};
use rune::{Cursor, Drag, El, Phase, ScrollSpec, Tx};

use crate::app::App;
use crate::files::{self, Target};
use crate::frame::Rect;
use crate::keys;
use crate::sidebar::parts::{Open, Part, is_open, parts};

/// The field that narrows it down.
pub const FILTER: &str = "side-filter";
/// The room it takes.
const FIELD: f32 = 42.0;

/// The room that the way to Options takes at the foot, and the least height of a sidebar that has
/// it. The shelf and the field are not to give way to it.
const FOOT: f32 = 42.0;
const LEAST: f32 = 220.0;
/// About as high as the name of a part with what is above it: how far the bar at the chosen place has to go.
const SECTION: f32 = 38.0;
/// The empty room after the last row.
const END: f32 = 12.0;

/// The room for the window's buttons at the top of the sidebar in the style of macOS, and the
/// corner of the sidebar there: that of the window, less the room between the two.
const LIGHTS: f32 = 44.0;
const CORNER: f32 = 18.0;

/// The sidebar in `rect`.
pub fn side(app: &App, rect: Rect) -> El {
    let is_mac = app.look.is_mac();
    let field = filter(app);
    let lights = if is_mac { LIGHTS } else { 0.0 };
    let taken = lights + if field.is_some() { FIELD } else { 0.0 };
    let has_room = rect.h >= LEAST && rect.h - app.shelf_high() - taken >= FOOT;
    let options = (app.look.is_windows() && has_room).then(|| options(app));
    let foot = if options.is_some() { FOOT } else { 0.0 };
    let list = rune::col().w_full().pb(END);
    let mut list = if is_mac { list } else { list.gap(1.0).pt(4.0) };
    let parts = parts(app);
    if parts.is_empty() && app.sidebar.sieve().is_some() {
        let c = &app.look.colors;
        let nothing = words("Nothing here has that name", style::META, c.quiet);
        list = list.child(nothing.px(10.0).py(12.0).role("status"));
    }
    // One place may stand here twice, as a bookmark and among the recent ones: the first is lit.
    let (mut here, mut down) = (None, 0.0);
    for part in &parts {
        if !part.key.is_empty() {
            down += SECTION;
        }
        for spot in &part.spots {
            if here.is_none() && app.is_at(&spot.goal) {
                here = Some((spot.key.as_str(), down));
            }
            down += rows::step(&app.look).iter().sum::<f32>();
        }
    }
    app.sidebar.went.to(here);
    let here = here.map(|(key, _)| key);
    for part in &parts {
        if !part.key.is_empty() {
            list = list.child(section(app, part));
        }
        for spot in &part.spots {
            list = list.child(rows::row(
                app,
                spot,
                here == Some(spot.key.as_str()),
                rect.w,
            ));
        }
    }
    let high = (rect.h - app.shelf_high() - taken - foot).max(0.0);
    // Where rows go on below the last one that is seen, a line says that they are cut there.
    let below = rect.y + taken + high + END;
    let edge = (options.is_some() && app.sidebar.end > below).then(|| {
        let line = rune::el().key("side-edge").mx(8.0).h(app.look.hair());
        line.fill(app.look.colors.line).inert().a11y_hidden()
    });
    if options.is_some() {
        list = list.on_layout_tx(move |app: &mut App, [_, y, _, high]: [f32; 4], tx| {
            let before = std::mem::replace(&mut app.sidebar.end, y + high);
            // Scrolling draws nothing anew but where the line comes or goes.
            if (before > below) == (app.sidebar.end > below) {
                tx.live_only();
            }
        });
    }
    let scroll = rune::col()
        .key("side-list")
        .size(rect.w, high)
        .px(if is_mac { rows::BESIDE } else { 8.0 })
        .scroll(ScrollSpec::default())
        .opacity(super::mac::faded(&app.look))
        .child(list);
    let grip = rune::el()
        .key("side-grip")
        .pin(None, Some(0.0), Some(0.0), None)
        .size(6.0, rect.h)
        .cursor(Cursor::ResizeColumn)
        .preserve_focus_on_press(true)
        .on_drag(|app: &mut App, drag: &mut Drag, _: &mut Tx| {
            if drag.phase == Phase::Down {
                drag.data = app.sidebar.width;
            }
            let by = if drag.cancelled() { 0.0 } else { drag.dx };
            app.sidebar.set_width(drag.data + by);
        });
    let shelf = files::shelf(app, rect.w - 16.0)
        .map(|shelf| shelf.pin(Some(8.0), None, None, Some(style::GAP + foot)));
    // The window's buttons are drawn over its head by the system.
    let head = is_mac.then(|| {
        rune::row()
            .key("side-head")
            .size(rect.w, LIGHTS)
            .px(8.0)
            .pb(LIGHTS - 36.0)
            .items_center()
            .justify_end()
            .window_drag()
            .child(super::mac::toggle(app))
    });
    let parts = head.into_iter().chain(field).chain([scroll]).chain(edge);
    let parts = parts.chain(shelf).chain(options).chain([grip]);
    let whole = rune::col().key("side");
    let whole = if is_mac {
        let glass = maia_ui::glass::Glass::regular().radius(app.look.corner(CORNER));
        glass.on(whole, super::mac::around(&app.look))
    } else {
        whole
    };
    app.look
        .slides(whole, Whence::Left, rect.w)
        .role("navigation")
        .label("Places")
        .pin(Some(rect.x), Some(rect.y), None, None)
        .size(rect.w, rect.h)
        .on_hover_change(|app: &mut App, on, _: &mut Tx| app.sidebar.is_pointed = on)
        .children(parts.map(El::instant_changes))
}

/// The way to Options in the manner of Windows: a quiet last row, apart from what scrolls.
fn options(app: &App) -> El {
    let (look, command) = (&app.look, Command::Options);
    let c = &look.colors;
    let row = rune::row()
        .key("side-options")
        .w_full()
        .h(style::HIGH)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("button")
        .child(rune::icon(&icons::SETTINGS, 16.0).color(c.quiet))
        .child(line("Options", style::TEXT, c.ink).truncate().min_w(0.0));
    let row = look.told(row, command.info().title, &keys::caps(&app.keymap, command));
    let row = look
        .answers(row, None)
        .on_press(move |app: &mut App, tx: &mut Tx| app.run(command, tx));
    rune::col()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(FOOT)
        .px(8.0)
        .pt(4.0)
        .child(row)
}

/// The field over the list, while there is one.
fn filter(app: &App) -> Option<El> {
    let look = &app.look;
    let edit = app.sidebar.filter.as_ref()?;
    let close = IconButton::new(look, "side-filter-close", &icons::X, "Close the filter")
        .size(24.0)
        .on_press(|app: &mut App, tx: &mut Tx| {
            app.close_side_filter(tx);
        })
        .el();
    let field = TextField::new(look, FILTER, edit, "Filter the sidebar")
        .hint("Filter")
        .icon(&icons::SEARCH)
        .on_window()
        .end([close])
        .el(
            |app: &mut App| {
                app.sidebar
                    .filter
                    .as_mut()
                    .unwrap_or(&mut app.input.nowhere)
            },
            |_: &mut App, _: &mut Tx| {},
            |app: &mut App, tx: &mut Tx| {
                // The one that fits best, the first of several.
                let all = parts(app).into_iter().flat_map(|part| part.spots);
                let best = all.rev().max_by_key(|spot| spot.fits);
                if let Some(goal) = best.map(|spot| spot.goal) {
                    app.close_side_filter(tx);
                    app.go_to_goal(&goal, Open::Here);
                }
            },
        );
    Some(
        rune::col()
            .w_full()
            .h(FIELD)
            .px(8.0)
            .pt(4.0)
            .child(field.w_full()),
    )
}

/// The name of a part, which folds it.
fn section(app: &App, part: &Part<'_>) -> El {
    let look = &app.look;
    let c = &look.colors;
    let (key, open) = (part.key, is_open(app, part.key));
    let count = (!open).then(|| line(part.count.to_string(), style::META, c.quiet));
    // What can be pressed is a little higher than the line in Finder, whose words stay where they are.
    let [high, above, lower, around] = if look.is_mac() {
        [24.0, 8.0, 5.0, 6.0]
    } else {
        [26.0, 12.0, 0.0, 10.0]
    };
    let row = rune::row()
        .key(format!("section/{key}"))
        .h(high)
        .mt(above)
        .pt(lower)
        .px(around)
        .gap(4.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .hover_group()
        .role("button")
        .expanded(open)
        .label(part.name)
        .child(line(part.name, style::HEAD, c.quiet))
        .child(
            rune::icon(chevron(open), 12.0)
                .color(c.faint)
                .group_opacity(if open { 0.0 } else { 1.0 }, 1.0),
        )
        .child(rune::el().grow(1.0))
        .children(count);
    let row = if open {
        row
    } else {
        row.a11y_value(part.count.to_string())
    };
    let row = look
        .answers(row, None)
        .on_press(move |app: &mut App, _: &mut Tx| {
            let closed = &mut app.saved.sidebar_collapsed;
            match closed.iter().position(|known| known == key) {
                Some(at) => {
                    closed.remove(at);
                }
                None => closed.push(key.to_owned()),
            }
            app.keep_saved();
        });
    if key == "bookmarks" {
        files::lands(app, row, Target::Bookmarks)
    } else {
        row
    }
}

impl App {
    /// Shows the field that narrows the sidebar down, and the sidebar with it.
    pub fn filter_side(&mut self, tx: &mut Tx) {
        self.sidebar.open = true;
        self.sidebar.filter.get_or_insert_with(Default::default);
        tx.focus_when_shown(FILTER, true);
    }

    /// Letters typed while the pointer is over the sidebar.
    pub fn type_over_side(&mut self, typed: &str, tx: &mut Tx) {
        let filter = self.sidebar.filter.take().unwrap_or_default();
        // Letters that come before the field has the keyboard go on from there.
        self.sidebar.filter = Some(rune::TextEdit::new(format!("{}{typed}", filter.text)));
        tx.focus_when_shown(FILTER, false);
    }

    /// Takes the field away. True when there was one.
    pub fn close_side_filter(&mut self, tx: &mut Tx) -> bool {
        let was = self.sidebar.filter.take().is_some();
        if was && tx.focused().is_some_and(|key| key.ends_with(FILTER)) {
            tx.blur();
        }
        was
    }
}
