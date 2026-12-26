//! What the sheets that find something have in common: a list the keys of the field move through,
//! and how a row of it looks.

use std::ops::Range;
use std::path::Path;

use maia_fs::fuzzy::Needle;
use maia_fs::kind::Kind;
use maia_ui::{Look, file_sign, folder_sign, hint, line, live_text, style};
use rune::{Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx};

use crate::app::App;
use crate::dialog::Dialog;
use crate::finder::whole;
use crate::keys;
use crate::list::lit;
use crate::signs;

/// Rows a page is, when the list does not say.
const PAGE: usize = 9;
/// Room around the rows of a sheet.
pub const EDGE: f32 = 8.0;
/// A row with one line.
pub const ONE: f32 = 32.0;
/// A row with two.
pub const TWO: f32 = 46.0;
/// A window narrower than this has no room for what keys do at the foot of a sheet.
pub const NARROW: f32 = 560.0;

/// Moves `at` among `count` rows as a key says. True when it was one that moves. Home and End are
/// the field's own while there is one, so they count only when it is `empty`.
pub fn step(at: &mut usize, count: usize, event: &KeyEvent, empty: bool) -> bool {
    let mods = event.mods;
    if !keys::plain(mods) || mods.shift {
        return false;
    }
    let last = count.saturating_sub(1);
    *at = match event.key {
        // Round and round, as in a menu.
        Key::Up => at.checked_sub(1).unwrap_or(last),
        Key::Down if *at >= last => 0,
        Key::Down => *at + 1,
        Key::PageUp => at.saturating_sub(PAGE),
        Key::PageDown => (*at + PAGE).min(last),
        Key::Home if empty => 0,
        Key::End if empty => last,
        _ => return false,
    };
    true
}

/// Whether a key is for the list: a button that has the focus keeps its own.
pub fn is_free(tx: &Tx) -> bool {
    let on_list = |key: &str| key.contains("/list");
    tx.text_focused() || tx.focused().is_none_or(on_list)
}

/// Whether this is Return for the row with the keyboard.
pub fn is_return(event: &KeyEvent, tx: &Tx) -> bool {
    event.key == Key::Enter && is_free(tx)
}

/// Whether this is the space bar for the row with the keyboard.
pub fn is_space(event: &KeyEvent, tx: &Tx) -> bool {
    matches!(&event.key, Key::Text(text) if text == " ") && is_free(tx)
}

/// The key of the row `at` of the list `key`.
pub fn row_key(key: &str, at: usize) -> String {
    format!("{key}/{at}")
}

/// The key of the row a field is said to be in, which is none while there are no rows.
pub fn lead(key: &str, count: usize, at: usize) -> String {
    if count > 0 {
        row_key(key, at)
    } else {
        String::new()
    }
}

/// Scrolls the list `key` to the row `at`.
pub fn reveal(tx: &mut Tx, key: &str, at: usize) {
    tx.scroll_into_view_in(key, row_key(key, at));
}

/// A list of `count` rows as high as `high` says, which draws only those on screen. It is as high
/// as they are, until there is no more room.
pub fn rows(
    app: &App,
    key: &'static str,
    count: usize,
    high: impl Fn(&App, usize) -> f32 + 'static,
    row: impl Fn(&App, usize) -> El + 'static,
) -> El {
    rows_seen(app, key, count, high, row, |_, _| {})
}

/// The same, which tells `seen` what rows are on screen.
pub fn rows_seen(
    app: &App,
    key: &'static str,
    count: usize,
    high: impl Fn(&App, usize) -> f32 + 'static,
    row: impl Fn(&App, usize) -> El + 'static,
    seen: impl Fn(&mut App, Range<usize>) + 'static,
) -> El {
    let whole = whole((0..count).map(|at| high(app, at)));
    let inside = rune::col()
        .key(format!("{key}/rows"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ONE,
            move |_: &App, at| row_key(key, at).into(),
            move |app: &App, at| row(app, at),
        )
        .virtual_row_heights(high)
        .on_visible_rows(move |app: &mut App, rows| {
            seen(app, rows);
            false
        });
    rune::col()
        .key(key)
        .w_full()
        .grow(1.0)
        .flex_basis(whole + EDGE * 2.0)
        .shrink()
        .min_h(0.0)
        .padding(EDGE)
        .scroll_margin(EDGE)
        .role("listbox")
        .label("Results")
        .scroll(ScrollSpec::default())
        .child(inside)
}

/// The same for a sheet without a field: the list has the keyboard, and the row `at` is where it
/// is.
pub fn rows_alone(
    app: &App,
    key: &'static str,
    count: usize,
    at: usize,
    high: impl Fn(&App, usize) -> f32 + 'static,
    row: impl Fn(&App, usize) -> El + 'static,
) -> El {
    rows(app, key, count, high, row)
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .active_descendant(row_key(key, at))
}

/// The height that `rows` of these heights take, for a sheet that is as high as what is in it.
#[expect(clippy::cast_precision_loss, reason = "a sheet shows a few dozen rows")]
pub fn high(count: usize, one: f32) -> f32 {
    count as f32 * one + EDGE * 2.0
}

/// The ground of a row, as it is where the keyboard is and elsewhere. What it says is its name.
pub fn row(look: &Look, high: f32, here: bool) -> El {
    let c = &look.colors;
    let row = rune::row()
        .w_full()
        .h(high)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .role("option")
        .a11y_selected(here)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring();
    if here {
        row.fill(c.selected)
    } else {
        row.hover_fill(c.hover).press_fill(c.press)
    }
}

/// The sign of a file or a folder by its name alone.
pub fn sign(look: &Look, path: &Path, folder: bool, size: f32) -> El {
    if folder {
        return folder_sign(look, size, None, None);
    }
    let name = path.file_name().unwrap_or(path.as_os_str());
    let kind = Kind::of(name.as_encoded_bytes(), false, false);
    file_sign(look, signs::of_kind(kind), size, None).a11y_hidden()
}

/// `name` with the letters that `typed` finds in the accent, cut at its end where there is no
/// room.
pub fn found(look: &Look, name: &str, typed: &str, font: rune::TextStyle, ink: Color) -> El {
    let places = (!typed.trim().is_empty())
        .then(|| Needle::new(typed).places(name))
        .flatten()
        .map(|(_, places)| places)
        .unwrap_or_default();
    lit(name.to_owned(), &places, font, ink, look.colors.accent_text).truncate()
}

/// The inks of a row's name and of the rest, where the keyboard is and elsewhere.
pub fn inks(look: &Look, here: bool) -> (Color, Color) {
    let c = &look.colors;
    if here {
        (c.on_selected, c.quiet_on_selected)
    } else {
        (c.ink, c.quiet)
    }
}

/// The words at the left of the foot of a sheet, which are read out when they change.
pub fn status(look: &Look, words: impl Into<String>) -> El {
    live_text(words, style::META, look.colors.quiet)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
}

/// What keys do, for the right of the foot; nothing in a window that is too narrow.
pub fn hints(look: &Look, wide: f32, hints: &[(&[&str], &str)]) -> Vec<El> {
    if wide < NARROW {
        return Vec::new();
    }
    let hints = hints.iter().map(|(keys, does)| hint(look, keys, does));
    hints.collect()
}

/// Words in place of the rows.
pub fn nothing(look: &Look, words: &str) -> El {
    rune::row()
        .w_full()
        .h(ONE + EDGE * 2.0 + 24.0)
        .px(18.0)
        .center()
        .child(line(words, style::TEXT, look.colors.quiet))
}

/// Words in place of the rows of [`rows_alone`]. They have the keyboard until rows come, so that
/// it is not a button that Return presses meanwhile.
pub fn nothing_alone(key: &'static str, words: El) -> El {
    rune::col()
        .key(key)
        .w_full()
        .role("listbox")
        .label("Results")
        .focusable(true)
        .autofocus()
        .no_focus_ring()
        .child(words)
}

/// Gives the list `key` the keyboard once its rows are there, unless a button has it.
pub fn take_keyboard(tx: &mut Tx, key: &str) {
    if is_free(tx) && !tx.text_focused() {
        tx.focus(key, false);
    }
}

/// The width of the window on the scale its parts are drawn at.
pub fn wide(cx: &rune::Cx<App>) -> f32 {
    cx.window_size().0
}

/// The same as [`on`] for a button that goes away when it is pressed: the keyboard goes back to
/// `home`, the list or the field, and not to whatever button is first.
pub fn on_and_back<T: Dialog>(
    home: &'static str,
    with: impl Fn(&mut T, &mut App, &mut Tx) -> crate::dialog::News + Clone + 'static,
) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
    let run = on(with);
    move |app: &mut App, tx: &mut Tx| {
        run(app, tx);
        if app.over.dialog.is_some() {
            tx.focus(home, false);
        }
    }
}

/// Runs `with` on the open dialog, when it is a `T`, and lets it close itself.
pub fn on<T: Dialog>(
    with: impl Fn(&mut T, &mut App, &mut Tx) -> crate::dialog::News + Clone + 'static,
) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
    move |app: &mut App, tx: &mut Tx| {
        app.in_dialog::<T>(|dialog, app| with(dialog, app, tx));
    }
}
