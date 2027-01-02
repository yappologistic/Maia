//! Dialogs in the manner of macOS 26. A question is a narrow alert: a picture, what is asked in bold,
//! what more there is to say, and large round buttons. What has parts of its own is as wide as it
//! says and has the same head and the same buttons at the end of its foot.
//!
//! Only looks and places differ here. Which button has the keyboard first, and so what Return does,
//! is up to who made the buttons.

use rune::{El, ScrollSpec, Tx};

use super::{Dialog, Stamp, body, main_first, scrim};
use crate::button::IconButton;
use crate::icons;
use crate::look::Look;
use crate::mac;
use crate::show::words;
use crate::style;

/// An alert, and how wide one is that has more to say.
const WIDE: f32 = 260.0;
const WIDER: f32 = 340.0;
/// More letters than this are too many for the narrow one: it would be a column.
const MANY: usize = 220;
/// From the edges to what is said, in an alert more so at its sides, and to the buttons.
const ROOM: f32 = 20.0;
const ALERT: f32 = 22.0;
const EDGE: f32 = 16.0;
/// Between buttons beside each other, and below each other.
const BESIDE: f32 = 8.0;
const BELOW: f32 = 6.0;
/// The least width of a button in a wide foot.
const LEAST: f32 = 70.0;
/// About as wide as a letter of what a button says, and what is beside its letters.
const LETTER: f32 = 7.2;
const AROUND: f32 = 28.0;
/// The sign of an alert, which stands over its title.
const SIGN: f32 = 40.0;

/// Whether `part` of a foot is a button.
fn is_button(part: &El) -> bool {
    part.role_name() == "button"
}

/// Whether `part` only parts what is beside it.
fn is_gap(part: &El) -> bool {
    part.label_ref().is_none() && part.text.is_none() && part.children.is_empty()
}

/// The words of buttons that close a dialog.
fn is_way_out(part: &El) -> bool {
    matches!(
        part.label_ref(),
        Some("Cancel" | "Close" | "Done" | "Not Now")
    )
}

/// `foot` with the button that closes the dialog before all else in it for the keyboard. It stands in
/// for the button in the corner that the other styles have: where nothing else asks for the keyboard
/// it is there first, and also when what had it is gone. Return must not do something just because
/// there is no button in the corner.
fn with_the_way_out(mut foot: Vec<El>) -> Vec<El> {
    if let Some(at) = foot.iter().position(is_way_out) {
        let part = foot.remove(at);
        foot.insert(at, part.tab_index(1));
    }
    foot
}

/// The element of `dialog`, which is not flush.
pub(super) fn el<S: 'static>(
    dialog: Dialog<'_>,
    close: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let is_alert = !dialog.foot.is_empty()
        && dialog.body.is_empty()
        && dialog.head.is_empty()
        && dialog.height.is_none();
    // An alert is glass. A sheet with parts of its own has the ground of a window.
    let on_glass = dialog.look.on_glass();
    let look = if is_alert { &on_glass } else { dialog.look };
    let c = &look.colors;
    let letters = dialog.about.chars().count();
    let wide = match (is_alert, letters > MANY) {
        (false, _) => dialog.width,
        (true, false) => WIDE,
        (true, true) => WIDER,
    };

    let name = words(dialog.title.clone(), mac::HEADLINE, c.ink).max_lines(8);
    let about = (!dialog.about.is_empty())
        .then(|| words(dialog.about, mac::BODY, c.ink).max_lines(if is_alert { 16 } else { 4 }));
    let said = rune::col()
        .grow(1.0)
        .min_w(0.0)
        .gap(if is_alert { 10.0 } else { 4.0 })
        .child(name.role("heading"))
        .children(about)
        .children(dialog.hint);
    let sign = dialog.icon.map(|icon| {
        let side = if is_alert { SIGN } else { 18.0 };
        rune::icon(icon, side).color(if is_alert { c.accent } else { c.quiet })
    });
    let sign = match dialog.stamp {
        Stamp::Sign(stamp) if is_alert => Some(stamp),
        Stamp::NoRoom if is_alert => None,
        _ => dialog.sign.or(sign),
    };
    // Whoever has only a pointer finds a way out: a button that closes it, or the one at the corner.
    let shut = (!dialog.foot.iter().any(is_way_out)).then(|| {
        let (key, at_corner) = (format!("{}/close", dialog.key), close.clone());
        IconButton::new(look, key, &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .size(mac::REGULAR)
            .on_press(move |state: &mut S, tx: &mut Tx| at_corner(state, tx))
            .el()
            .mt(-4.0)
            .mr(-8.0)
    });
    let head = if is_alert {
        let above = sign.map(|sign| rune::row().w_full().pb(EDGE).ml(ROOM - ALERT).child(sign));
        rune::col()
            .children(above)
            .child(rune::row().w_full().child(said.w_full()).children(shut))
            .pb(EDGE)
    } else {
        rune::row()
            .gap(10.0)
            .items_start()
            .children(sign)
            .child(said)
            .children(dialog.head)
            .children(shut)
            .pb(if dialog.body.is_empty() { ROOM } else { 12.0 })
    };
    let side = if is_alert { ALERT } else { ROOM };
    let head = head.w_full().px(side).pt(ROOM);
    // In a window without the room for all of it the words move, and every button stays.
    let head = if is_alert {
        let moves = rune::col().w_full().shrink().min_h(0.0);
        moves.scroll(ScrollSpec::default()).child(head)
    } else {
        head
    };

    let is_answered = dialog.alert || !dialog.foot.is_empty();
    let parts = with_the_way_out(dialog.foot);
    let foot = (!parts.is_empty()).then(|| {
        if is_alert {
            foot_of_alert(look, parts, wide - 2.0 * EDGE)
        } else {
            foot(look, parts)
        }
    });
    let mut panel = rune::col()
        .key(dialog.key.clone())
        .w(wide)
        .role(if dialog.alert {
            "alertdialog"
        } else {
            "dialog"
        })
        .label(dialog.title)
        .modal_tx(!is_answered, move |state: &mut S, tx: &mut Tx| {
            close(state, tx);
        })
        .child(head.instant_changes())
        .children(body(look, dialog.body, false).map(El::instant_changes))
        .children(foot.map(El::instant_changes));
    if let Some(height) = dialog.height {
        panel = panel.h(height);
    }
    let panel = if is_alert {
        look.floats(panel, style::SHEET)
    } else {
        look.window_ground(panel, look.corner(style::SHEET))
    };
    let panel = panel.clip_soft(0.0);
    let panel = if is_alert {
        look.grows(panel)
    } else {
        look.unrolls(panel)
    };
    scrim(look, format!("{}/scrim", dialog.key))
        .padding(16.0)
        .justify_center()
        .child(panel.max_w_full().shrink().min_h(0.0))
}

/// `part` as large as buttons of dialogs are, when it is one.
fn large(look: &Look, part: El) -> El {
    if is_button(&part) {
        let round = look.within(mac::BIG / 2.0, 0.0);
        part.h(mac::BIG).radius(round).min_w(LEAST)
    } else {
        part
    }
}

/// The buttons of an alert with `room` for them. Two short ones share it, the main one at the end.
/// More, or longer ones, are below each other: the main one first, and the way out last.
fn foot_of_alert(look: &Look, parts: Vec<El>, room: f32) -> El {
    let (buttons, others): (Vec<El>, Vec<El>) = parts
        .into_iter()
        .filter(|part| is_button(part) || !is_gap(part))
        .partition(is_button);
    let share = (room - BESIDE) / 2.0;
    let has_room = |part: &El| {
        let letters = part.label_ref().map_or(0, |label| label.chars().count());
        letters as f32 * LETTER + AROUND <= share
    };
    let is_shared = buttons.len() == 2 && buttons.iter().all(has_room);
    let buttons = if is_shared {
        let buttons = buttons
            .into_iter()
            .map(|part| large(look, part).w(0.0).grow(1.0));
        rune::row().w_full().gap(BESIDE).children(buttons)
    } else {
        let buttons = main_first(buttons).into_iter();
        let buttons = buttons.map(|part| large(look, part).w_full());
        rune::col().w_full().gap(BELOW).children(buttons)
    };
    rune::col()
        .w_full()
        .shrink_by(0.0)
        .px(EDGE)
        .pb(EDGE)
        .gap(12.0)
        .children(others)
        .child(buttons)
}

/// The foot of a wider dialog, in the order it was given: that is the one of macOS.
fn foot(look: &Look, parts: Vec<El>) -> El {
    rune::row()
        .w_full()
        .flex_wrap()
        .gap(BESIDE)
        .items_center()
        .justify_end()
        .px(ROOM)
        .pt(4.0)
        .pb(ROOM)
        .children(parts.into_iter().map(|part| large(look, part)))
}

#[cfg(test)]
mod tests {
    use rune::El;

    use super::*;
    use crate::shape::Style;

    fn look() -> Look {
        Look {
            style: Style::Mac,
            ..Look::new(maia_theme::by_id(maia_theme::OF_MAC.0).colors())
        }
    }

    fn button(name: &str) -> El {
        rune::row().role("button").label(name)
    }

    fn said(parts: &[&str]) -> Vec<String> {
        let parts = parts.iter().map(|name| button(name)).collect();
        let foot = foot_of_alert(&look(), parts, WIDE - 2.0 * EDGE);
        let buttons = foot.children.last().expect("there are buttons");
        let names = buttons.children.iter().filter_map(El::label_ref);
        names.map(str::to_owned).collect()
    }

    #[test]
    fn the_main_button_of_an_alert_is_at_the_end_or_at_the_top() {
        assert_eq!(said(&["Cancel", "Replace"]), ["Cancel", "Replace"]);
        assert_eq!(
            said(&["Cancel", "Don’t Save", "Save"]),
            ["Save", "Don’t Save", "Cancel"]
        );
        assert_eq!(
            said(&["Cancel", "Empty the Trash Immediately"]),
            ["Empty the Trash Immediately", "Cancel"]
        );
        assert_eq!(said(&["Close"]), ["Close"]);
    }

    #[test]
    fn what_is_no_button_stays_and_is_not_made_one() {
        let parts = vec![
            rune::text("3 of 4"),
            rune::spacer(),
            button("Cancel"),
            button("Go"),
        ];
        let foot = foot_of_alert(&look(), parts, 228.0);
        assert_eq!(foot.children.len(), 2);
        let parts = vec![rune::text("3 of 4"), rune::spacer(), button("Cancel")];
        assert_eq!(super::foot(&look(), parts).children.len(), 3);
    }
}
