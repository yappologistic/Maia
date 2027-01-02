//! How Options is drawn.

use std::borrow::Cow;

use maia_config::Command;
use maia_ui::{
    Dialog as Sheet, IconButton, Look, OnCard, RAIL, Segments, Select, Slider, Style, TextField,
    empty, found, icons, in_rail, key_caps, line, rail, style, switch, words,
};
use rune::{Cx, El, GrowthSpec, ScrollSpec, TextStyle, Tx};

use super::table::{ALL, Deed, Number, Opt, Own, Part};
use super::{FIND, LIST, Line, Options, PAUSE, own, signs};
use crate::app::App;
use crate::dialog::News;
use crate::keys::caps;
use crate::palette::Typed;

/// Its size where the window has the room.
const SIZE: [f32; 2] = [820.0, 620.0];
/// Under this the parts at the side are signs only.
const NARROW: f32 = 640.0;
/// Under this a wide control stands below the words about it.
const STACKED: f32 = 460.0;
/// The height of the keys of a command.
const KEYS: f32 = 36.0;
/// The height of a heading, with the room over it. On macOS its card is further from the one above.
const HEAD: f32 = 40.0;
const MAC_HEAD: f32 = 56.0;
/// The least height of a row on a card of macOS.
const MAC_ROW: f32 = 37.0;
/// The height of a card, between two of them, and the signs on them, as they are seen.
const CARD: f32 = 68.0;
const APART: f32 = 4.0;
const SIGN: f32 = 20.0;
/// The height of the title of a part on a page.
const TITLE: f32 = 44.0;
/// How wide the side of a page is at least and at most, and its cards at most. Longer lines are not
/// read well.
const NAV: [f32; 2] = [196.0, 260.0];
const WIDEST: f32 = 930.0;
/// The room beside the cards, where what is beside the parts is as wide as the other.
const BESIDE: f32 = 36.0;
const ROOMY: f32 = 560.0;
/// The most lines that an explanation has. The style of Windows has more for a small window.
const LINES: usize = 3;
/// Letters of all the names of a choice up to which they stand side by side.
const ROOM: usize = 32;

/// The key of a line.
pub fn key_of(line: Line) -> String {
    match line {
        Line::Head(name) => format!("options/head/{name}"),
        Line::One(at) => format!("options/one/{at}"),
        Line::Keys(command) => format!("options/keys/{}", command.info().id),
    }
}

/// The key of what sets the option at `at`.
pub fn control_of(at: usize) -> String {
    format!("options/set/{at}")
}

/// All of it: over the window, or in the manner of Windows in its place, as a page.
pub fn view(it: &Options, app: &App, cx: &mut Cx<App>) -> El {
    if app.look.is_windows() {
        return page(it, app, cx);
    }
    if app.look.is_mac() {
        return super::mac::view(it, app, cx);
    }
    let look = &app.look;
    let (wide, _) = cx.window_size();
    let whole = SIZE[0].min(wide - 48.0);
    let named = wide >= NARROW;
    let room = whole - if named { 169.0 } else { 49.0 };
    let find = find(it, look).w((whole - 170.0).clamp(120.0, 260.0));
    let [with, without] = RAIL;
    let side = side(it, look, named, if named { with } else { without });
    let middle = rune::row()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(side)
        .child(list(it, app, room, 8.0));
    Sheet::new(look, "options", "Options")
        .width(SIZE[0])
        .height(SIZE[1])
        .flush()
        .head([find])
        .body([maia_ui::hairline(look), middle])
        .el(Options::leave)
}

/// The same as a page that fills the window: the way back is where a window has its name, the parts
/// and what finds an option are at the side, and the cards have a width that can be read.
fn page(it: &Options, app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    let c = &look.colors;
    let (wide, high) = cx.window_size();
    let insets = cx.chrome_insets();
    let named = wide >= NARROW;
    let [_, signs] = RAIL;
    let nav = if named {
        (wide * 0.28).clamp(NAV[0], NAV[1])
    } else {
        signs
    };
    let beside = if wide - nav >= ROOMY { BESIDE } else { 8.0 };
    let room = (wide - nav - 2.0 * beside).min(WIDEST);
    let back = IconButton::new(look, "options/close", &icons::ARROW_LEFT, "Back")
        .keys(vec!["Esc".into()])
        .on_press(Options::leave)
        .el();
    let bar = rune::row()
        .w_full()
        .h(style::BAR)
        .pl(insets.leading + style::GAP + 4.0)
        .pr(insets.trailing + style::GAP)
        .gap(10.0)
        .items_center()
        .window_drag()
        .child(back)
        .child(line("Options", style::META, c.ink));
    let find = find(it, look).w_full();
    let (at_side, over) = if named {
        (Some(rune::row().w_full().px(8.0).pt(6.0).child(find)), None)
    } else {
        let find = rune::row().w_full().px(8.0).pb(8.0).child(find);
        (None, Some(find))
    };
    let side = rune::col()
        .w(nav)
        .h_full()
        .children(at_side)
        .child(side(it, look, named, nav).shrink().min_h(0.0));
    let content = rune::col()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .children(over)
        .child(list(it, app, room, beside));
    let body = rune::row()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(side)
        .child(content);
    rune::col()
        .key("options")
        .role("dialog")
        .label("Options")
        .pin(Some(0.0), Some(0.0), None, None)
        .size(wide, high)
        .fill(c.desk)
        .modal_tx(false, Options::leave)
        .child(bar)
        .child(body)
}

/// The field that finds an option.
pub(super) fn find(it: &Options, look: &Look) -> El {
    let field = TextField::new(look, FIND, &it.find, "Search options")
        .icon(&icons::SEARCH)
        .first();
    let field = if look.is_mac() {
        field.hint("Search").on_window()
    } else {
        field
    };
    field.el(
        |app: &mut App| app.field_in(|it: &mut Options| &mut it.find),
        |app: &mut App, tx: &mut Tx| {
            app.in_dialog(|it: &mut Options, _| {
                it.look();
                News::Some
            });
            tx.scroll_to_instant(LIST, 0.0, 0.0);
        },
        |_: &mut App, _: &mut Tx| {},
    )
}

/// The parts of Options in a rail that is `wide` points wide, with their names where they are to be
/// `named`.
pub(super) fn side(it: &Options, look: &Look, named: bool, wide: f32) -> El {
    let chosen = Part::ALL.iter().position(|part| *part == it.part);
    let chosen = chosen.filter(|_| !it.searches());
    let key = format!("options/part/{}", it.part.name());
    it.went
        .to(chosen.map(|at| (key.as_str(), in_rail(look, at))));
    let parts = Part::ALL.into_iter().map(|part| {
        maia_ui::Part {
            key: format!("options/part/{}", part.name()),
            icon: part.icon(),
            name: part.name().into(),
            end: String::new(),
            on: part == it.part && !it.searches(),
            faint: false,
        }
        .el(look, &it.went, named)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.options_part = part;
            app.in_dialog(|it: &mut Options, app| {
                it.take(app);
                it.turn(part, tx);
                News::Some
            });
        })
    });
    let parts = parts.collect();
    rail(look, "options/parts", "Parts of Options", wide, parts)
}

/// What is listed, `room` points wide and at least `beside` from the edges.
pub(super) fn list(it: &Options, app: &App, room: f32, beside: f32) -> El {
    let look = &app.look;
    let list = rune::col()
        .key(LIST)
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .px(beside)
        .pt(if look.is_mac() { 0.0 } else { 4.0 })
        .pb(match look.style {
            Style::Own => 12.0,
            Style::Windows => 24.0,
            Style::Mac => 20.0,
        })
        .scroll(ScrollSpec::default())
        .scroll_margin(12.0);
    if it.lines.is_empty() {
        let none = empty(
            look,
            &icons::SEARCH,
            "No option matches",
            "Options are found by their names and by what they are about.",
            None,
        );
        return list.center().child(none);
    }
    let (list, lines) = (list, lines(it, app, room));
    if !look.is_windows() {
        return list.children(lines);
    }
    // On a page of its own each part says what it is.
    let title = (!it.searches()).then(|| {
        rune::row()
            .h(TITLE)
            .items_center()
            .child(line(it.part.name(), look.page_title(), look.colors.ink).role("heading"))
    });
    // In the middle of a window that is wider than anybody reads.
    let column = rune::col().w(room).shrink_by(0.0);
    list.items_center()
        .child(column.children(title).children(lines))
}

fn lines(it: &Options, app: &App, room: f32) -> Vec<El> {
    // Every command there is: only those in sight are made.
    if it.part == Part::Keys && !it.searches() {
        let rows = rune::col()
            .key("options/commands")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                it.lines.len(),
                KEYS,
                |app: &App, at| {
                    let it = app.dialog_ref::<Options>();
                    let line = it.and_then(|it| it.lines.get(at));
                    Cow::Owned(line.map_or_else(|| at.to_string(), |line| key_of(*line)))
                },
                |app: &App, at| {
                    let it = app.dialog_ref::<Options>();
                    let line = it.and_then(|it| Some((it, *it.lines.get(at)?)));
                    line.map_or_else(rune::el, |(it, _)| app.seek(one(it, app, at, 0.0)))
                },
            )
            .virtual_row_heights(|app: &App, at| {
                let it = app.dialog_ref::<Options>()?;
                Some(match it.lines.get(at)? {
                    Line::Head(_) => head_high(&app.look, at),
                    _ => keys_high(&app.look),
                })
            });
        return vec![rows];
    }
    let lines = 0..it.lines.len();
    lines.map(|at| one(it, app, at, room)).collect()
}

/// The height of the heading that is the line `nth`.
fn head_high(look: &Look, nth: usize) -> f32 {
    match (look.is_mac(), nth) {
        (true, 0) => MAC_HEAD - 14.0,
        (true, _) => MAC_HEAD,
        (false, _) => HEAD,
    }
}

/// The height of a command and its keys.
fn keys_high(look: &Look) -> f32 {
    if look.is_mac() { MAC_ROW } else { KEYS }
}

/// The line at `nth`.
fn one(it: &Options, app: &App, nth: usize, room: f32) -> El {
    let Some(&line_) = it.lines.get(nth) else {
        return rune::el();
    };
    let look = &app.look;
    let above = nth.checked_sub(1).and_then(|nth| it.lines.get(nth));
    let below = it.lines.get(nth + 1);
    let place = OnCard {
        first: above.is_none_or(|above| parts(it, look, *above, line_)),
        last: below.is_none_or(|below| parts(it, look, line_, *below)),
    };
    let c = &look.colors;
    let on = it.marked() == Some(line_);
    let row = match line_ {
        Line::Head(name) => {
            return rune::row()
                .key(key_of(line_))
                .w_full()
                .h(head_high(look, nth))
                .px(match look.style {
                    Style::Own => 12.0,
                    Style::Windows => 1.0,
                    Style::Mac => 10.0,
                })
                .pb(if look.is_mac() { 10.0 } else { 6.0 })
                .items_end()
                .child(line(name, style::SECTION, c.ink).role("heading"));
        }
        Line::Keys(command) => keys(it, app, command),
        Line::One(at) => {
            let Some(opt) = ALL.get(at) else {
                return rune::el();
            };
            option(it, app, at, opt, room)
        }
    };
    let is_card = look.is_windows();
    let row = row
        .key(key_of(line_))
        .w_full()
        .px(if is_card && room >= STACKED {
            look.seen(16.0)
        } else if look.is_mac() {
            10.0
        } else {
            12.0
        })
        .radius(look.corner(style::CONTROL));
    let row = look.on_card(row, place);
    let after_card = matches!((above, line_), (Some(Line::One(_)), Line::One(_)));
    let row = if is_card && place.first && after_card {
        row.mt(look.seen(APART))
    } else {
        row
    };
    // On that ground the switches and fields of the row would be lost with the strongest contrast,
    // and on that of macOS always.
    match (on, c.strong || look.is_mac()) {
        (true, true) => row.border(2.0, c.cursor),
        (true, false) => row.fill(c.selected),
        _ => row,
    }
}

/// Whether a card ends between the lines `above` and `below` of `it`. Every option has one of its
/// own, with those on it that depend on it, and keys below each other are one. On macOS all options
/// under a heading are on one card.
fn parts(it: &Options, look: &Look, above: Line, below: Line) -> bool {
    if look.is_mac() {
        return matches!(above, Line::Head(_)) || matches!(below, Line::Head(_));
    }
    match (above, below) {
        (Line::Head(_), _) | (_, Line::Head(_)) | (Line::One(_), Line::Keys(_)) => true,
        (Line::Keys(_), Line::Keys(_)) => false,
        (_, Line::One(at)) => it.searches() || ALL.get(at).is_none_or(|opt| opt.under.is_none()),
    }
}

/// A command and its keys.
fn keys(it: &Options, app: &App, command: Command) -> El {
    let look = &app.look;
    let c = &look.colors;
    let info = command.info();
    let typed = Typed::new(&it.find.text);
    let caps = caps(&app.keymap, command);
    let says = match caps.join(" ").as_str() {
        "" => format!("{}: no keys", info.title),
        keys => format!("{}: {keys}", info.title),
    };
    let end = if caps.is_empty() {
        line("Set keys", style::META, c.quiet).group_opacity(0.0, 1.0)
    } else {
        key_caps(look, &caps)
    };
    let row = rune::row()
        .h(keys_high(look))
        .gap(12.0)
        .items_center()
        .role("button")
        .label(says)
        .hover_group()
        .child(
            found(
                info.title,
                &typed.places(info.title),
                style::TEXT,
                c.inks(false),
            )
            .grow(1.0)
            .shrink()
            .min_w(0.0),
        )
        .child(end.a11y_hidden());
    look.answers(row, None)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.in_dialog(|it: &mut Options, app| {
                it.act(app, Line::Keys(command), tx);
                News::Some
            });
        })
}

/// What the option is called, with a button that puts it back when it is not as usual.
fn titled(look: &Look, typed: &Typed, at: usize, opt: &'static Opt, is_changed: bool) -> El {
    let reset = is_changed.then(|| {
        IconButton::new(
            look,
            format!("options/usual/{at}"),
            // That of the manner of Windows is among the signs of Windows, as those beside it.
            if look.is_windows() {
                &icons::UNDO_2
            } else {
                &icons::ROTATE_CCW
            },
            format!("Put back: {}", opt.title),
        )
        .size(if look.is_mac() { 20.0 } else { 24.0 })
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.in_dialog(|it: &mut Options, app| {
                it.put_back(app, at);
                News::Some
            });
        })
        .el()
    });
    let places = typed.places(opt.title);
    let name = found(opt.title, &places, look.label(), look.colors.inks(false));
    rune::row()
        .gap(4.0)
        .min_h(if look.is_mac() { 16.0 } else { 20.0 })
        .items_center()
        .child(name.shrink())
        .children(reset.map(|reset| reset.my(-3.0)))
}

/// The type of what is said under a title.
fn small(look: &Look) -> TextStyle {
    if look.is_mac() {
        look.caption()
    } else {
        style::META
    }
}

/// What is said of the option under its title: something wrong always, the rest unless lists
/// are to be compact. A search also says which part it is from.
fn explained(it: &Options, app: &App, opt: &'static Opt) -> Option<El> {
    let c = &app.look.colors;
    let is_compact = app.settings.compact_lists;
    let (about, wrong) = own::about(app, opt);
    if is_compact && !wrong {
        return None;
    }
    let about = if !it.searches() || is_compact {
        about.into_owned()
    } else if about.is_empty() {
        opt.part.name().to_owned()
    } else {
        format!("{}. {about}", opt.part.name())
    };
    let ink = if wrong {
        app.look.read_on(c.warn, app.look.answer_ground())
    } else {
        c.quiet
    };
    let most = if app.look.is_windows() {
        LINES + 2
    } else {
        LINES
    };
    (!about.is_empty()).then(|| words(about, small(&app.look), ink).max_lines(most))
}

fn option(it: &Options, app: &App, at: usize, opt: &'static Opt, room: f32) -> El {
    let (look, settings) = (&app.look, &app.settings);
    let live = opt.is_live(settings);
    // One that waits for another says for which.
    let waits = (!live).then(|| opt.waits_for()).flatten();
    let waits = waits.map(|of| {
        let of = format!("Depends on “{}”", of.title);
        words(of, small(look), look.colors.quiet)
    });
    let is_changed = live && !opt.is_usual(settings);
    let typed = Typed::new(&it.find.text);
    let text = rune::col()
        .gap(if look.is_mac() { 2.0 } else { 1.0 })
        .min_w(0.0)
        .shrink()
        .child(titled(&app.look, &typed, at, opt, is_changed))
        .children(explained(it, app, opt))
        .children(waits);
    let stacks = room < STACKED
        && !matches!(
            opt.deed,
            Deed::Switch(..) | Deed::Own(Own::Default | Own::Picker)
        );
    let control = control(it, app, at, opt, room);
    let is_card = look.is_windows();
    let below = if opt.under.is_some() && !it.searches() && !is_card {
        18.0
    } else {
        0.0
    };
    // One without a sign of its own stands in line with the one above, which it depends on. Where
    // there is little room it is for the words.
    let sign = (is_card && room >= STACKED).then(|| {
        let sign =
            signs::of(opt).map(|sign| rune::icon(sign, look.seen(SIGN)).color(look.colors.ink));
        rune::row()
            .size(look.seen(SIGN), look.seen(SIGN))
            .center()
            .mr(look.seen(4.0))
            .children(sign)
    });
    let row = if stacks {
        let both = rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(6.0)
            .items_start()
            .child(text.w_full())
            .child(control);
        rune::row().gap(16.0).children(sign).child(both)
    } else {
        rune::row()
            .gap(16.0)
            .items_center()
            .children(sign)
            .child(text.grow(1.0))
            .child(control)
    };
    let row = rune::col()
        .w_full()
        .pl(below)
        .pt(if is_card || look.is_mac() { 10.0 } else { 7.0 })
        // The line to the next row is in it on macOS.
        .pb(match (is_card, look.is_mac()) {
            (_, true) => 11.0,
            (true, _) => 10.0,
            (false, _) => 7.0,
        })
        .min_h(match (settings.compact_lists, is_card) {
            _ if look.is_mac() => MAC_ROW,
            (true, _) => 38.0,
            (false, true) => look.seen(CARD),
            (false, false) => 44.0,
        })
        .justify_center()
        .child(row.w_full());
    let row = if live {
        row
    } else {
        row.opacity(0.45).disabled(true).inert()
    };
    rune::row().child(row)
}

fn control(it: &Options, app: &App, at: usize, opt: &'static Opt, room: f32) -> El {
    let look = &app.look;
    let settings = &app.settings;
    let key = control_of(at);
    match &opt.deed {
        Deed::Switch(get, set) => {
            let (set, on) = (*set, get(settings));
            let switch = switch(look, key, opt.title, on, move |app: &mut App, on, _| {
                set(&mut app.settings, on);
                app.keep_settings();
            });
            worded(look, switch, on, room)
        }
        Deed::Choice(names, get, set) => {
            let (set, now) = (*set, get(settings));
            let set = move |app: &mut App, to: usize, _: &mut Tx| {
                set(&mut app.settings, to);
                app.keep_settings();
            };
            let letters: usize = names.iter().map(|name| name.chars().count()).sum();
            if letters <= ROOM && names.len() <= 3 {
                Segments::new(look, key, opt.title, names.iter().copied(), now).el(set)
            } else {
                Select::new(look, key, opt.title, names.iter().copied(), Some(now))
                    .on_card()
                    .open(it.open == Some(at))
                    .width(160.0)
                    .el(shows(at), set)
            }
        }
        Deed::Number(number) => slider(it, app, at, opt, number),
        Deed::Text(hint, ..) => field(it, app, at, opt.title, hint),
        Deed::Own(own) => own::control(it, app, at, *own, room),
    }
}

/// `switch` with a word before it that says whether it is `on`, where the style has that and the
/// options have the `room` for it.
pub fn worded(look: &Look, switch: El, on: bool, room: f32) -> El {
    if !look.is_windows() || room < STACKED {
        return switch;
    }
    let word = line(if on { "On" } else { "Off" }, style::TEXT, look.colors.ink);
    let row = rune::row().gap(10.0).items_center();
    row.child(word.a11y_hidden()).child(switch)
}

/// Opens and closes the choices of the option at `at`.
pub fn shows(at: usize) -> impl Fn(&mut App, bool) {
    move |app: &mut App, open| {
        app.in_dialog(|it: &mut Options, _| {
            it.open = open.then_some(at);
            News::Some
        });
    }
}

fn slider(it: &Options, app: &App, at: usize, opt: &Opt, number: &'static Number) -> El {
    let look = &app.look;
    let held = it.pulls.filter(|(held, _)| *held == at);
    let now = held.map_or_else(|| (number.get)(&app.settings), |(_, now)| now);
    let says = (number.says)(now);
    rune::row()
        .gap(10.0)
        .items_center()
        .child(rune::row().w(48.0).justify_end().a11y_hidden().child(line(
            says.clone(),
            if look.is_mac() {
                style::TEXT
            } else {
                style::META
            },
            look.colors.quiet,
        )))
        .child(
            Slider::new(look, control_of(at), opt.title, now, number.ends)
                .step(number.step)
                .says(says)
                .el(move |app: &mut App, to, done, _| {
                    let waits = number.late && !done;
                    app.in_dialog(|it: &mut Options, _| {
                        it.pulls = waits.then_some((at, to));
                        News::Some
                    });
                    if !waits {
                        (number.set)(&mut app.settings, to);
                        app.keep_settings();
                    }
                }),
        )
}

/// A field for the text of the option at `at`, called `title`.
pub fn field(it: &Options, app: &App, at: usize, title: &str, hint: &str) -> El {
    let edit = it.edits.get(&at).cloned().unwrap_or_default();
    TextField::new(&app.look, control_of(at), &edit, title)
        .hint(hint)
        .el(
            move |app: &mut App| app.field_in(|it: &mut Options| it.edits.entry(at).or_default()),
            move |app: &mut App, tx: &mut Tx| {
                let due = tx.clock() + PAUSE;
                app.in_dialog(|it: &mut Options, _| {
                    it.due = Some((at, due));
                    News::Some
                });
            },
            |app: &mut App, _: &mut Tx| {
                app.in_dialog(|it: &mut Options, app| {
                    it.take(app);
                    News::Some
                });
            },
        )
        .w(200.0)
}
