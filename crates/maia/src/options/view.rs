//! How Options is drawn.

use std::borrow::Cow;

use maia_config::Command;
use maia_ui::{
    Dialog as Sheet, IconButton, Look, Segments, Select, Slider, TextField, empty, found, icons,
    key_caps, line, rail, style, switch, words,
};
use rune::{Cx, El, GrowthSpec, ScrollSpec, Tx};

use super::table::{ALL, Deed, Number, Opt, Own, Part};
use super::{FIND, LIST, Line, Options, PAUSE, own};
use crate::app::App;
use crate::dialog::{News, edit_in};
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
/// The height of a heading, with the room over it.
const HEAD: f32 = 40.0;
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

/// All of it.
pub fn view(it: &Options, app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    let (wide, _) = cx.window_size();
    let whole = SIZE[0].min(wide - 48.0);
    let named = wide >= NARROW;
    let room = whole - if named { 169.0 } else { 49.0 };
    let find = TextField::new(look, FIND, &it.find, "Search options")
        .icon(&icons::SEARCH)
        .first()
        .el(
            |app: &mut App| edit_in(app, |it: &mut Options| &mut it.find),
            |app: &mut App, tx: &mut Tx| {
                app.in_dialog(|it: &mut Options, _| {
                    it.look();
                    News::Some
                });
                tx.scroll_to_instant(LIST, 0.0, 0.0);
            },
            |_: &mut App, _: &mut Tx| {},
        )
        .w((whole - 170.0).clamp(120.0, 260.0));
    let parts = Part::ALL.into_iter().map(|part| {
        maia_ui::Part {
            key: format!("options/part/{}", part.name()),
            icon: part.icon(),
            name: part.name().into(),
            end: String::new(),
            on: part == it.part && !it.searches(),
            faint: false,
        }
        .el(look, named)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.options_part = part;
            app.in_dialog(|it: &mut Options, app| {
                it.take(app);
                it.turn(part, tx);
                News::Some
            });
        })
    });
    let side = rail(
        look,
        "options/parts",
        "Parts of Options",
        named,
        parts.collect(),
    );
    let middle = rune::row()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(side)
        .child(list(it, app, room));
    Sheet::new(look, "options", "Options")
        .width(SIZE[0])
        .height(SIZE[1])
        .flush()
        .head([find])
        .body([maia_ui::hairline(look), middle])
        .el(Options::leave)
}

fn list(it: &Options, app: &App, room: f32) -> El {
    let list = rune::col()
        .key(LIST)
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .px(8.0)
        .pt(4.0)
        .pb(12.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(12.0);
    if it.lines.is_empty() {
        let none = empty(
            &app.look,
            &icons::SEARCH,
            "No option matches",
            "Options are found by their names and by what they are about.",
            None,
        );
        return list.center().child(none);
    }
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
                    line.map_or_else(rune::el, |(it, line)| app.seek(one(it, app, line, 0.0)))
                },
            )
            .virtual_row_heights(|app: &App, at| {
                let it = app.dialog_ref::<Options>()?;
                Some(match it.lines.get(at)? {
                    Line::Head(_) => HEAD,
                    _ => KEYS,
                })
            });
        return list.child(rows);
    }
    let lines = it.lines.iter().map(|line| one(it, app, *line, room));
    list.children(lines)
}

fn one(it: &Options, app: &App, line_: Line, room: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let on = it.marked() == Some(line_);
    let row = match line_ {
        Line::Head(name) => {
            return rune::row()
                .key(key_of(line_))
                .w_full()
                .h(HEAD)
                .px(12.0)
                .pb(6.0)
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
    let row = row
        .key(key_of(line_))
        .w_full()
        .px(12.0)
        .radius(look.corner(style::CONTROL));
    if on { row.fill(c.selected) } else { row }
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
        .h(KEYS)
        .gap(12.0)
        .items_center()
        .role("button")
        .label(says)
        .hover_group()
        .child(
            found(
                look,
                info.title,
                &typed.places(info.title),
                style::TEXT,
                c.ink,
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
            &icons::ROTATE_CCW,
            format!("Put back: {}", opt.title),
        )
        .size(24.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.in_dialog(|it: &mut Options, app| {
                it.put_back(app, at);
                News::Some
            });
        })
        .el()
    });
    let places = typed.places(opt.title);
    let name = found(look, opt.title, &places, style::LABEL, look.colors.ink);
    rune::row()
        .gap(4.0)
        .min_h(20.0)
        .items_center()
        .child(name.shrink())
        .children(reset.map(|reset| reset.my(-3.0)))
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
    let ink = if wrong { c.warn } else { c.quiet };
    (!about.is_empty()).then(|| words(about, style::META, ink).max_lines(3))
}

fn option(it: &Options, app: &App, at: usize, opt: &'static Opt, room: f32) -> El {
    let settings = &app.settings;
    let live = opt.is_live(settings);
    let is_changed = live && !opt.is_usual(settings);
    let typed = Typed::new(&it.find.text);
    let text = rune::col()
        .gap(1.0)
        .min_w(0.0)
        .shrink()
        .child(titled(&app.look, &typed, at, opt, is_changed))
        .children(explained(it, app, opt));
    let stacks = room < STACKED
        && !matches!(
            opt.deed,
            Deed::Switch(..) | Deed::Own(Own::Default | Own::Picker)
        );
    let control = control(it, app, at, opt);
    let below = if opt.under.is_some() && !it.searches() {
        18.0
    } else {
        0.0
    };
    let row = if stacks {
        rune::col()
            .gap(6.0)
            .items_start()
            .child(text.w_full())
            .child(control)
    } else {
        rune::row()
            .gap(16.0)
            .items_center()
            .child(text.grow(1.0))
            .child(control)
    };
    let row = rune::col()
        .w_full()
        .pl(below)
        .py(7.0)
        .min_h(if settings.compact_lists { 38.0 } else { 44.0 })
        .justify_center()
        .child(row.w_full());
    let row = if live {
        row
    } else {
        row.opacity(0.45).disabled(true).inert()
    };
    rune::row().child(row)
}

fn control(it: &Options, app: &App, at: usize, opt: &'static Opt) -> El {
    let look = &app.look;
    let settings = &app.settings;
    let key = control_of(at);
    match &opt.deed {
        Deed::Switch(get, set) => {
            let set = *set;
            switch(
                look,
                key,
                opt.title,
                get(settings),
                move |app: &mut App, on, _| {
                    set(&mut app.settings, on);
                    app.keep_settings();
                },
            )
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
                    .open(it.open == Some(at))
                    .width(160.0)
                    .el(shows(at), set)
            }
        }
        Deed::Number(number) => slider(it, app, at, opt, number),
        Deed::Text(hint, ..) => field(it, app, at, opt.title, hint),
        Deed::Own(own) => own::control(it, app, at, *own),
    }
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
            style::META,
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
            move |app: &mut App| edit_in(app, |it: &mut Options| it.edits.entry(at).or_default()),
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
