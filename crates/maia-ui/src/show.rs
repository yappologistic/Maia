//! What is only looked at: text, lines, key caps, how far something is.

use rune::{Align, Color, El, Icon, LiveRegion, LoopSpec, Span, TextStyle, Transition};

use crate::button::Button;
use crate::icons;
use crate::look::{Inks, Look};
use crate::style;
use crate::sys::{CAPS, TOGETHER};

/// Seconds that are waited for something before it is said that it takes long.
const LATE: f32 = 0.2;

/// Whether `letter` is a mark that has what follows it run the other way.
pub(crate) fn turns(letter: char) -> bool {
    matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `text` with a sign in the place of each mark that has what follows it run the other way: what
/// reads `invoice_exe.jpg` may be `invoice_gpj.exe` with one. Letters that are written from right
/// to left need none. Every letter keeps its place.
fn straight(text: String) -> String {
    if text.is_ascii() || !text.contains(turns) {
        return text;
    }
    text.replace(turns, "\u{fffd}")
}

/// Text on one line, cut with an ellipsis where there is no room.
pub fn line(words: impl Into<String>, font: TextStyle, color: Color) -> El {
    let words = straight(words.into());
    rune::text(words).font(font).color(color).truncate()
}

/// Text on as many lines as it needs.
pub fn words(words: impl Into<String>, font: TextStyle, color: Color) -> El {
    rune::text(straight(words.into()))
        .font(font)
        .color(color)
        .wrap()
        .min_w(0.0)
}

/// Text on one line whose letters at `places`, counted in `char`s and in order, are in the accent:
/// those that a search found.
pub fn found(words: &str, places: &[usize], font: TextStyle, inks: Inks) -> El {
    if places.is_empty() {
        return line(words, font, inks.name);
    }
    let mut spans: Vec<Span> = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    let mut places = places.iter().peekable();
    let lit = |(from, to): (usize, usize)| Span::new(from, to).color(inks.found).weight(650.0);
    for (n, (at, letter)) in words.char_indices().enumerate() {
        let end = at + letter.len_utf8();
        run = match (run, places.next_if_eq(&&n).is_some()) {
            (Some((from, _)), true) => Some((from, end)),
            (None, true) => Some((at, end)),
            (over, false) => {
                spans.extend(over.map(lit));
                None
            }
        };
    }
    spans.extend(run.map(lit));
    rune::rich(straight(words.to_owned()), spans)
        .font(font)
        .color(inks.name)
        .truncate()
}

/// Text in the font of code that can be selected and copied.
pub fn mono(look: &Look, words: impl Into<String>) -> El {
    rune::text(straight(words.into()))
        .font(style::CODE)
        .color(look.colors.ink)
        .wrap()
        .min_w(0.0)
        .selectable(true)
}

/// Words that a screen reader reads out as they change.
pub fn live_text(words: impl Into<String>, font: TextStyle, color: Color) -> El {
    line(words, font, color)
        .role("status")
        .live_region(LiveRegion::Polite)
}

/// A line between two regions, as wide as what it is in.
pub fn hairline(look: &Look) -> El {
    if look.is_windows() {
        // As many whole dots thick wherever it falls: lines above each other that differ by one
        // are seen to.
        return rune::rule(look.hair(), look.colors.line).w_full();
    }
    rune::el().w_full().h(look.hair()).fill(look.colors.line)
}

/// A dot of `color`.
pub fn dot(color: Color, size: f32) -> El {
    rune::el().size(size, size).radius(size * 0.5).fill(color)
}

/// `key` as it is written on this system.
pub(crate) fn cap(key: &str) -> &str {
    let known = CAPS.iter().find(|(name, _)| *name == key);
    known.map_or(key, |(_, sign)| sign)
}

/// Keys that are held together, written as "Ctrl+Enter", as this system writes them in a line of
/// text.
pub fn chord(keys: &str) -> String {
    let keys: Vec<&str> = keys.split('+').map(cap).collect();
    keys.join(TOGETHER)
}

/// `keys` as they are on a keyboard.
pub fn key_caps(look: &Look, keys: &[String]) -> El {
    if look.is_mac() {
        return keys_at_end(look, keys, None);
    }
    let c = &look.colors;
    let cap = |key: &String| {
        rune::row()
            .h(18.0)
            .min_w(18.0)
            .px(5.0)
            .center()
            .radius(look.corner(style::TINY))
            .fill(c.field)
            .border(1.0, c.line)
            .child(
                rune::text(cap(key).to_owned())
                    .font(style::SMALL)
                    .color(c.quiet)
                    .nowrap(),
            )
    };
    rune::row()
        .gap(3.0)
        .items_center()
        .a11y_hidden()
        .children(keys.iter().map(cap))
}

/// `keys` at the end of a line that does what they do: as they are on a keyboard, or in the manner
/// of Windows as quiet words, and in that of macOS as signs one after the other.
pub(crate) fn keys_at_end(look: &Look, keys: &[String], ink: Option<Color>) -> El {
    if look.is_mac() {
        let ink = ink.unwrap_or(look.colors.quiet);
        let signs: String = in_order(keys).into_iter().map(cap).collect();
        return line(signs, look.label(), ink).a11y_hidden();
    }
    if !look.is_windows() {
        return key_caps(look, keys);
    }
    let keys: Vec<&str> = keys.iter().map(|key| cap(key)).collect();
    line(keys.join(TOGETHER), style::META, look.colors.quiet).a11y_hidden()
}

/// The keys that are held while another is pressed, in the order in which macOS writes them.
const ORDER: [&str; 4] = ["Control", "Alt", "Shift", "Ctrl"];

/// `keys` with those that are held in the order of macOS. Keys pressed one after the other stay as
/// they are.
fn in_order(keys: &[String]) -> Vec<&str> {
    let mut keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    if let Some((_, held)) = keys.split_last_mut()
        && held.iter().all(|key| ORDER.contains(key))
    {
        held.sort_by_key(|key| ORDER.iter().position(|it| it == key));
    }
    keys
}

/// How wide the column of each key that is held is in a menu of macOS, and that of the one pressed
/// with them: where all are letters, and where one has a sign that is wider.
const HELD: f32 = 14.0;
const PRESSED: [f32; 2] = [11.0, 15.5];
const WIDE: [&str; 3] = ["Backspace", "Delete", "Enter"];

/// How wide the column of the key that is pressed is in a menu whose lines have `keys`.
pub(crate) fn column_of<'a>(keys: impl IntoIterator<Item = &'a [String]>) -> f32 {
    let mut pressed = keys.into_iter().filter_map(<[String]>::last);
    let [letters, signs] = PRESSED;
    if pressed.any(|key| WIDE.contains(&key.as_str())) {
        signs
    } else {
        letters
    }
}

/// `keys` at the end of a line of a menu of macOS: those that are held have a column each, and the
/// one that is pressed with them one of `column`, so that it begins at the same place in every line.
pub(crate) fn keys_in_columns(look: &Look, keys: &[String], column: f32) -> El {
    let ink = look.colors.quiet;
    let keys = in_order(keys);
    let (pressed, held) = keys
        .split_last()
        .map_or(("", keys.as_slice()), |(last, held)| (cap(last), held));
    let held = held.iter().map(|key| {
        let sign = cap(key);
        let is_word = sign.chars().count() > 1;
        rune::row()
            .min_w(HELD)
            .pr(if is_word { 4.0 } else { 0.0 })
            .child(line(sign, look.label(), ink))
    });
    let pressed = rune::row()
        .min_w(column)
        .child(line(pressed.to_owned(), look.label(), ink));
    rune::row().a11y_hidden().children(held).child(pressed)
}

/// How much of its colour is in the ground of a badge.
const TINT: f32 = 0.13;

/// A few letters or a number on a ground of its own.
pub fn badge(look: &Look, words: impl Into<String>, ink: Color) -> El {
    let (ground, ink) = look.own_tint(ink, TINT);
    rune::row()
        .h(18.0)
        .px(6.0)
        .center()
        .radius(look.corner(9.0))
        .fill(ground)
        .child(
            rune::text(words.into())
                .font(style::SMALL)
                .color(ink)
                .nowrap(),
        )
}

/// A ring that turns. It is only seen once it was waited for a while: what is quick needs no
/// sign.
pub fn spinner(look: &Look, size: f32, color: Color) -> El {
    let ring = rune::icon(&icons::SPINNER, size)
        .key("spinner")
        .color(color)
        .a11y_hidden();
    if look.still {
        return ring;
    }
    late(
        look,
        ring.looping(LoopSpec::rotation(0.9)).animated_changes(),
    )
}

/// `el`, but only once it has been waited for a while: what is quick needs no sign.
pub fn late(look: &Look, el: El) -> El {
    if look.still {
        return el;
    }
    el.transition(Transition::opacity())
        .enter_delay(LATE)
        .enter_in_instant()
}

/// The arrow of something that folds: down over what it holds, to the side of what is hidden.
pub fn chevron(is_open: bool) -> &'static Icon {
    if is_open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    }
}

/// How much of something there is, from 0 to 1.
pub fn meter(look: &Look, share: f32, color: Color) -> El {
    let share = share.clamp(0.0, 1.0);
    rune::el()
        .w_full()
        .h(4.0)
        .radius(look.corner(2.0))
        .fill(look.colors.press)
        .clip_soft(0.0)
        .child(
            rune::el()
                .h_full()
                .w_frac(share)
                .radius(look.corner(2.0))
                .fill(color),
        )
}

/// How far something is that goes on, from 0 to 1. In the manner of Windows the way that is still
/// to go is a thin line.
pub fn progress(look: &Look, share: f32, color: Color) -> El {
    if look.is_mac() {
        // The line around it stays where nothing is done yet, and what is done lies over it.
        let way = rune::el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(look.corner(4.0))
            .fill(look.mac_card())
            .border(1.0, look.mac_frame());
        let done = rune::el()
            .h_full()
            .w_frac(share.clamp(0.0, 1.0))
            .radius(look.corner(4.0))
            .fill(color);
        return rune::el().w_full().h(8.0).child(way).child(done);
    }
    if !look.is_windows() {
        return meter(look, share, color);
    }
    let high = look.seen(3.0);
    let way = rune::el()
        .w_full()
        .h(look.hair())
        .fill(look.colors.ink.alpha(0.45));
    let done = rune::el()
        .key("done")
        .pin(Some(0.0), Some(0.0), None, None)
        .h(high)
        .w_frac(share.clamp(0.0, 1.0))
        .radius(look.corner(high / 2.0))
        .fill(color);
    rune::col()
        .w_full()
        .h(high)
        .justify_center()
        .child(way)
        .child(done)
}

/// What stands where there is nothing: a sign, what is so, why, and what can be done.
pub fn empty(
    look: &Look,
    icon: &'static Icon,
    title: impl Into<String>,
    why: impl Into<String>,
    action: Option<Button<'_>>,
) -> El {
    let c = &look.colors;
    let why = why.into();
    let more = (!why.is_empty()).then(|| {
        words(why, style::TEXT, c.quiet)
            .max_w(340.0)
            .align(Align::Center)
    });
    rune::col()
        .w_full()
        .h_full()
        .padding(24.0)
        .center()
        .gap(6.0)
        .child(rune::icon(icon, 32.0).color(c.faint).mb(6.0))
        .child(words(title, style::SECTION, c.ink).align(Align::Center))
        .children(more)
        .children(action.map(|button| button.el().mt(10.0)))
}

/// A line that says what to mind, in the colour of how much it matters.
pub fn notice(look: &Look, icon: &'static Icon, color: Color, what: impl Into<String>) -> El {
    rune::row()
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(8.0)
        .items_start()
        .radius(look.corner(style::CONTROL))
        .fill(color.alpha(0.1))
        .child(rune::icon(icon, 16.0).color(color).mt(1.0))
        .child(words(what, style::TEXT, look.colors.ink).grow(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_be_read_as_another_one() {
        let name = "invoice_\u{202e}gpj.exe";
        assert_eq!(straight(name.into()), "invoice_\u{fffd}gpj.exe");
        for plain in [
            "a \u{2014} \u{201c}b\u{201d}",
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt",
        ] {
            assert_eq!(straight(plain.into()), plain);
        }
    }

    #[test]
    fn a_sign_wider_than_a_letter_makes_room_in_every_line_of_a_menu() {
        let keys = |keys: &[&str]| -> Vec<String> { keys.iter().map(|&key| key.into()).collect() };
        let (letter, none) = (keys(&["Ctrl", "X"]), keys(&[]));
        let trash = keys(&["Ctrl", "Backspace"]);
        let column = |lines: &[&Vec<String>]| column_of(lines.iter().map(|keys| keys.as_slice()));
        // Measured on macOS 26 in a menu with both kinds of keys, and in one with letters alone.
        assert!((column(&[&letter, &none]) - 11.0).abs() < 0.5);
        assert!((column(&[&letter, &trash, &none]) - 15.5).abs() < 0.5);
        assert!((column(&[]) - 11.0).abs() < 0.5);
    }

    #[test]
    fn keys_that_are_held_are_written_in_the_order_of_macos() {
        let order = |keys: &[&str]| {
            let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
            in_order(&keys).join(" ")
        };
        assert_eq!(order(&["Ctrl", "Shift", "N"]), "Shift Ctrl N");
        let all = ["Ctrl", "Shift", "Alt", "Control", "C"];
        assert_eq!(order(&all), "Control Alt Shift Ctrl C");
        assert_eq!(order(&["G", "G"]), "G G");
        assert_eq!(order(&["Shift"]), "Shift");
        assert_eq!(order(&[]), "");
    }
}
