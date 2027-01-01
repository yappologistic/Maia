//! What the steps of the tour and What's New are put together from.

use maia_config::settings::Settings;
use maia_theme::{OF_MAC, OF_WINDOWS, Theme};
use maia_ui::{Look, Segments, Stamp, icons, line, style, switch, words};
use rune::{Cx, El, Icon, Tx};

use crate::app::App;

/// The height of a setting.
const ROW: f32 = 46.0;
/// Below this width what is chosen stands under its name.
const BESIDE: f32 = 520.0;
/// The room between two cards, and their least width.
const GAP: f32 = 10.0;
const CARD: f32 = 78.0;
/// The least height of a window whose alerts have a sign over what they ask: in a lower one the sign
/// would stand where the question is.
const STAMPED: f32 = 400.0;

/// Maia's own sign, `size` points wide.
pub fn mark(app: &App, size: f32) -> El {
    let sign = rune::el().size(size, size).a11y_hidden();
    match &app.setup.mark {
        Some(pixels) => sign.pixels(pixels),
        None => sign,
    }
}

/// Maia's own sign as an alert of macOS has it, where the window is high enough. The other styles
/// have none there.
pub fn stamp(app: &App, cx: &Cx<App>) -> Stamp {
    let (_, high) = cx.window_size();
    if !app.look.is_mac() {
        Stamp::None
    } else if high < STAMPED {
        Stamp::NoRoom
    } else {
        Stamp::Sign(mark(app, 64.0))
    }
}

/// The ground that a small window stands on: that of the window itself, with a breath of the
/// accent.
pub fn ground(look: &Look) -> rune::Color {
    let c = &look.colors;
    if c.strong {
        return c.desk;
    }
    maia_theme::between(c.desk, c.accent, if c.dark { 0.05 } else { 0.07 })
}

/// Whether something is done: a ring, and then a check that draws itself.
pub fn done(app: &App, is: bool) -> El {
    let look = &app.look;
    let c = &look.colors;
    let ring = rune::row()
        .key(if is { "done" } else { "open" })
        .size(20.0, 20.0)
        .shrink_by(0.0)
        .center()
        .radius(10.0)
        .a11y_hidden();
    if !is {
        return ring.border(1.5, c.faint);
    }
    let check = rune::icon(&icons::CHECK, 13.0).color(c.on_accent);
    let check = if app.is_still() {
        check
    } else {
        look.draws(check, 13.0)
    };
    ring.fill(c.accent).child(check)
}

/// `text` as the heading of a step or of a page.
pub fn heading(look: &Look, text: &str) -> El {
    words(text, style::LARGE, look.colors.ink).role("heading")
}

/// The heading of a part of a step.
pub fn part(look: &Look, text: &str) -> El {
    line(text.to_owned(), style::SECTION, look.colors.ink).role("heading")
}

/// Themes to begin with: the plain ones, and a few that look like nothing else.
const THEMES: [&str; 6] = ["Day", "Night", "Graphite", "TokyoNight", "Mocha", "Paper"];

/// The one on the card `at`. In the manner of a system its own two are the plain ones.
fn theme(look: &Look, at: usize) -> Option<&'static Theme> {
    let id = match at {
        0 if look.is_windows() => OF_WINDOWS.0,
        1 if look.is_windows() => OF_WINDOWS.1,
        0 if look.is_mac() => OF_MAC.0,
        1 if look.is_mac() => OF_MAC.1,
        _ => THEMES.get(at)?,
    };
    Some(maia_theme::by_id(id))
}

/// A window in `theme` as small as a stamp.
fn small(look: &Look, theme: &Theme) -> El {
    let c = theme.colors();
    let bar = |share: f32, ink| {
        rune::el()
            .w_frac(share)
            .h(4.0)
            .radius(look.corner(2.0))
            .fill(ink)
    };
    let part = || rune::col().gap(6.0).justify_center().h_full();
    let side = part()
        .w_frac(0.3)
        .px(7.0)
        .child(bar(1.0, c.accent))
        .child(bar(0.8, c.faint))
        .child(bar(0.9, c.faint));
    let row = |share, is_on: bool| {
        let row = rune::row().w_full().h(11.0).px(5.0).items_center();
        let ink = if is_on { c.on_selected } else { c.ink };
        let row = row.radius(look.corner(3.0)).child(bar(share, ink));
        if is_on { row.fill(c.selected) } else { row }
    };
    let sheet = part()
        .grow(1.0)
        .gap(2.0)
        .px(4.0)
        .radius(look.corner(5.0))
        .fill(c.sheet)
        .child(row(0.75, false))
        .child(row(0.55, true))
        .child(row(0.65, false));
    rune::row()
        .padding(5.0)
        .fill(c.desk)
        .a11y_hidden()
        .child(side)
        .child(sheet)
}

/// The themes as small pictures in `room`. The window is in one while the hand is at it.
pub fn themes(app: &App, room: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let kept = app.theme().id;
    let count = THEMES.len();
    let fit = (((room + GAP) / (CARD + GAP)).max(1.0) as usize).min(count);
    // Rows of as many each.
    let fit = (1..=fit)
        .rev()
        .find(|fit| count.is_multiple_of(*fit))
        .unwrap_or(1);
    let wide = ((room + GAP) / fit as f32 - GAP).floor();
    let cards = (0..count).filter_map(|at| Some((at, theme(look, at)?)));
    let cards = cards.map(|(at, theme)| {
        let is_kept = theme.id == kept;
        // The line around the one that is chosen has its room around the others too.
        let ring = rune::col()
            .w_full()
            .padding(3.0)
            .radius(look.corner(style::MENU))
            .border(
                2.0,
                if is_kept {
                    c.accent
                } else {
                    rune::Color::TRANSPARENT
                },
            )
            .child(
                small(look, theme)
                    .w_full()
                    .h(60.0)
                    .radius(look.corner(style::CONTROL))
                    .border(look.hair(), c.line),
            );
        let ink = if is_kept { c.ink } else { c.quiet };
        // On one line in each of them.
        let name = theme.name.trim_start_matches("Catppuccin ");
        let name = line(name, style::META, ink);
        rune::col()
            .key(format!("tour/theme/{at}"))
            .w(wide)
            .gap(5.0)
            .items_center()
            .role("radio")
            .label(theme.name)
            .checked(is_kept)
            .focus_selected(is_kept)
            .focusable(true)
            .focus_ring(2.0, 1.0, look.ring())
            .press_on_return()
            .radius(look.corner(style::MENU))
            .child(ring)
            .child(name)
            .on_press(move |app: &mut App, _: &mut Tx| app.keep_theme(theme))
            .on_hover_change(move |app: &mut App, is_over, _: &mut Tx| {
                app.try_theme(is_over.then_some(theme));
            })
    });
    rune::row()
        .w_full()
        .flex_wrap()
        .gap(GAP)
        .role("radiogroup")
        .label("Theme")
        .focus_group()
        .children(cards)
}

/// A setting: its name, a few words about it, and what it is set with.
pub fn setting(look: &Look, name: &str, about: &str, control: El, room: f32) -> El {
    let c = &look.colors;
    let is_beside = room >= BESIDE || control.role_name() == "switch";
    let said = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(line(name.to_owned(), look.label(), c.ink).a11y_hidden())
        .children((!about.is_empty()).then(|| words(about, style::META, c.quiet)));
    let row = if is_beside {
        rune::row()
            .gap(20.0)
            .items_center()
            .child(said)
            .child(control)
    } else {
        rune::col()
            .gap(6.0)
            .items_start()
            .justify_center()
            .child(rune::row().w_full().child(said))
            .child(control)
    };
    let row = row.w_full().min_h(ROW).py(5.0);
    if look.is_windows() {
        // A card of its own there.
        return row
            .min_h(look.seen(60.0))
            .px(14.0)
            .radius(look.corner(style::CONTROL))
            .fill(c.raised)
            .border(look.hair(), c.line);
    }
    row
}

/// A setting that is on or off.
pub fn turned(
    app: &App,
    [name, about]: [&str; 2],
    is_on: bool,
    is_off: bool,
    set: impl Fn(&mut App, bool) + 'static,
) -> El {
    let look = &app.look;
    let turn = switch(
        look,
        format!("tour/{name}"),
        name,
        is_on,
        move |app: &mut App, on, _: &mut Tx| set(app, on),
    );
    let turn = if is_off {
        turn.opacity(0.45).disabled(true).inert()
    } else {
        turn
    };
    setting(look, name, about, turn, f32::MAX)
}

/// The same for one that is nothing but a setting.
pub fn kept(app: &App, about: [&'static str; 2], is_on: bool, set: fn(&mut Settings, bool)) -> El {
    turned(app, about, is_on, false, move |app, on| {
        set(&mut app.settings, on);
        app.keep_settings();
    })
}

/// A setting that is one of a few.
pub fn one_of<const N: usize>(
    app: &App,
    name: &'static str,
    about: &str,
    names: [&'static str; N],
    at: Option<usize>,
    room: f32,
    set: fn(&mut Settings, usize),
) -> El {
    let look = &app.look;
    // None of them holds where something else was set in Options.
    let choice = Segments::new(look, format!("tour/{name}"), name, names, at.unwrap_or(N));
    let choice = choice.el(move |app: &mut App, at, _: &mut Tx| {
        set(&mut app.settings, at);
        app.keep_settings();
    });
    setting(look, name, about, choice, room)
}

/// A sign on a ground of its own.
pub fn badge(look: &Look, icon: &'static Icon, side: f32) -> El {
    let c = &look.colors;
    rune::row()
        .size(side, side)
        .shrink_by(0.0)
        .center()
        .radius(look.corner(style::TAB))
        .fill(maia_theme::between(c.sheet, c.accent, 0.12))
        .a11y_hidden()
        .child(rune::icon(icon, (side * 0.5).round()).color(c.accent_text))
}
