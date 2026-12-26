//! Windows in small, drawn in the colours of the one they are in.

use std::rc::Rc;

use maia_config::Command;
use maia_ui::{icons, key_caps, line, style, words};
use rune::{El, Icon, Tx};

use crate::app::App;
use crate::keys::caps;
use crate::palette::sign;

/// The least width of a card.
const CARD: f32 = 170.0;
/// The room between two.
const GAP: f32 = 12.0;

/// Maia's own sign, `size` points wide.
pub fn mark(app: &App, size: f32) -> El {
    let sign = rune::el().size(size, size).a11y_hidden();
    match &app.setup.mark {
        Some(pixels) => sign.pixels(pixels),
        None => sign,
    }
}

/// What a card shows, what it is called, a few words about it, and whether it is chosen.
pub type Card = (El, &'static str, &'static str, bool);

/// Cards side by side, of which one is chosen.
pub fn choices(
    app: &App,
    key: &str,
    label: &str,
    room: f32,
    cards: Vec<Card>,
    choose: impl Fn(&mut App, usize) + 'static,
) -> El {
    let look = &app.look;
    let c = &look.colors;
    let choose = Rc::new(choose);
    let count = cards.len();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few cards, never fewer than one"
    )]
    let fit = (((room + GAP) / (CARD + GAP)).max(1.0) as usize).min(count.max(1));
    #[expect(clippy::cast_precision_loss, reason = "a few cards")]
    let wide = ((room + GAP) / fit as f32 - GAP).floor();
    let cards = cards
        .into_iter()
        .enumerate()
        .map(|(at, (picture, name, about, on))| {
            let choose = Rc::clone(&choose);
            let card = rune::col()
                .key(format!("{key}/{at}"))
                .w(wide)
                .role("radio")
                .label(if about.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}. {about}")
                })
                .checked(on)
                .focus_selected(on)
                .radius(look.corner(style::MENU))
                .border(
                    if on { 2.0 } else { 1.0 },
                    if on { c.accent } else { c.line },
                );
            let about = (!about.is_empty()).then(|| line(about, style::META, c.quiet));
            look.answers(card, None)
                .child(picture.w_full().a11y_hidden())
                .child(
                    rune::col()
                        .w_full()
                        .px(12.0)
                        .py(8.0)
                        .child(line(name, style::LABEL, c.ink))
                        .children(about),
                )
                .on_press(move |app: &mut App, _: &mut Tx| choose(app, at))
        });
    rune::row()
        .w_full()
        .flex_wrap()
        .gap(GAP)
        .role("radiogroup")
        .label(label)
        .focus_group()
        .children(cards)
}

fn bar(app: &App, wide: f32, high: f32, color: rune::Color) -> El {
    rune::el()
        .size(wide, high)
        .radius(app.look.corner(high / 2.0))
        .fill(color)
}

/// A few rows with the text `share` as large as usual and `between` as much room.
pub fn small_window(app: &App, share: f32, between: f32) -> El {
    let c = &app.look.colors;
    let rows = [44.0, 62.0, 36.0].map(|wide| {
        rune::row()
            .h(18.0 * between * share)
            .gap(7.0)
            .items_center()
            .child(rune::icon(&icons::FOLDER, 11.0 * share).color(c.accent_text))
            .child(bar(app, wide * share, 5.0 * share, c.quiet))
    });
    rune::col().h(84.0).px(16.0).justify_center().children(rows)
}

/// A list with the hidden folders in it or without.
pub fn listed(app: &App, hidden: bool) -> El {
    let c = &app.look.colors;
    let all = [
        (".cache", true),
        ("Documents", false),
        (".local", true),
        ("Music", false),
        ("Pictures", false),
    ];
    let rows = all.into_iter().filter(|(_, dot)| hidden || !dot);
    let rows = rows.map(|(name, dot)| {
        let ink = if dot { c.quiet } else { c.ink };
        rune::row()
            .h(20.0)
            .gap(8.0)
            .items_center()
            .child(rune::icon(&icons::FOLDER, 13.0).color(c.accent_text))
            .child(line(name, style::META, ink))
    });
    rune::col().h(116.0).px(14.0).pt(8.0).children(rows)
}

/// A window of its own to look at, in the middle of the page.
fn window(app: &App, room: f32) -> El {
    let look = &app.look;
    rune::col()
        .w(room.min(460.0))
        .radius(look.corner(style::SHEET))
        .fill(look.colors.desk)
        .border(1.0, look.colors.line)
        .padding(10.0)
        .a11y_hidden()
}

/// Commands that the letters `text` find.
pub fn commands(app: &App, room: f32, text: &str, found: &[Command]) -> El {
    let rows = found.iter().map(|command| {
        let end = key_caps(&app.look, &caps(&app.keymap, *command));
        (sign(*command), command.info().title, end)
    });
    typed(app, room, text, rows.collect())
}

/// Folders that they find.
pub fn folders(app: &App, room: f32, text: &str, found: &[(&'static str, &'static str)]) -> El {
    let rows = found.iter().map(|(name, within)| {
        let end = line(*within, style::META, app.look.colors.quiet);
        (&icons::FOLDER, *name, end)
    });
    typed(app, room, text, rows.collect())
}

fn typed(app: &App, room: f32, text: &str, rows: Vec<(&'static Icon, &'static str, El)>) -> El {
    let look = &app.look;
    let c = &look.colors;
    let field = rune::row()
        .h(38.0)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .child(rune::icon(&icons::SEARCH, 16.0).color(c.quiet))
        .child(line(text, style::TYPED, c.ink))
        .child(rune::el().size(1.5, 18.0).ml(-9.0).fill(c.accent));
    let rows = rows.into_iter().enumerate().map(|(at, (icon, name, end))| {
        let row = rune::row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(10.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .child(rune::icon(icon, 15.0).color(c.quiet))
            .child(line(name, style::TEXT, c.ink).grow(1.0))
            .child(end);
        if at == 0 { row.fill(c.selected) } else { row }
    });
    let sheet = rune::col()
        .w_full()
        .radius(look.corner(style::MENU))
        .fill(c.sheet)
        .child(field)
        .child(maia_ui::hairline(look))
        .child(rune::col().w_full().padding(5.0).children(rows));
    window(app, room).child(sheet)
}

fn sheet(app: &App, names: &[(&'static str, bool)], on: Option<usize>) -> El {
    let look = &app.look;
    let c = &look.colors;
    let rows = names.iter().enumerate().map(|(at, (name, folder))| {
        let icon = if *folder {
            &icons::FOLDER
        } else {
            &icons::FILE_TEXT
        };
        let row = rune::row()
            .w_full()
            .h(26.0)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::TINY))
            .child(rune::icon(icon, 14.0).color(if *folder { c.accent_text } else { c.quiet }))
            .child(line(*name, style::META, c.ink).grow(1.0));
        if on == Some(at) {
            row.fill(c.selected)
        } else {
            row
        }
    });
    rune::col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .padding(6.0)
        .radius(look.corner(style::MENU))
        .fill(c.sheet)
        .children(rows)
}

/// Two folders beside each other.
pub fn beside(app: &App, room: f32) -> El {
    let left = [
        ("Camera", true),
        ("beach.jpg", false),
        ("harbor.jpg", false),
        ("notes.md", false),
    ];
    let right = [("2024", true), ("2025", true), ("beach.jpg", false)];
    window(app, room).child(
        rune::row()
            .w_full()
            .gap(8.0)
            .child(sheet(app, &left, Some(1)))
            .child(sheet(app, &right, Some(2))),
    )
}

/// A list and what is in the file that is chosen.
pub fn look_inside(app: &App, room: f32) -> El {
    let c = &app.look.colors;
    let left = [
        ("Camera", true),
        ("beach.jpg", false),
        ("harbor.jpg", false),
        ("notes.md", false),
    ];
    let text = [120.0, 150.0, 96.0, 0.0, 140.0, 112.0];
    let text = text.map(|wide| bar(app, wide, 5.0, c.faint));
    let inside = rune::col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .padding(12.0)
        .gap(8.0)
        .clip_rounded(app.look.corner(style::MENU))
        .fill(c.sheet)
        .child(line("Notes", style::SECTION, c.ink))
        .children(text);
    window(app, room).child(
        rune::row()
            .w_full()
            .gap(8.0)
            .child(sheet(app, &left, Some(3)))
            .child(inside),
    )
}

/// Files with what git knows of them.
pub fn git(app: &App, room: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let rows = [
        (&icons::FOLDER, "src", "3 changed", c.warn),
        (&icons::FILE_TEXT, "lamp.rs", "New", c.good),
        (&icons::FILE_TEXT, "main.rs", "Changed", c.warn),
        (&icons::FILE_TEXT, "readme.md", "", c.quiet),
    ];
    let rows = rows.map(|(icon, name, state, ink)| {
        rune::row()
            .w_full()
            .h(30.0)
            .px(10.0)
            .gap(10.0)
            .items_center()
            .child(rune::icon(icon, 15.0).color(c.quiet))
            .child(line(name, style::TEXT, c.ink).grow(1.0))
            .child(line(state, style::META, ink))
    });
    let foot = rune::row()
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .child(rune::icon(&icons::GIT_BRANCH, 14.0).color(c.quiet))
        .child(words("main", style::META, c.quiet));
    let sheet = rune::col()
        .w_full()
        .padding(5.0)
        .radius(look.corner(style::MENU))
        .fill(c.sheet)
        .children(rows)
        .child(maia_ui::hairline(look))
        .child(foot);
    window(app, room).child(sheet)
}
