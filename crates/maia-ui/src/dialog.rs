//! What is asked and shown over the window.

mod mac;

use rune::{Color, El, Icon, ScrollSpec, Tx};

use crate::button::IconButton;
use crate::icons;
use crate::look::Look;
use crate::show::{hairline, line, words};
use crate::style;

/// A layer over the whole window that keeps the hand off what is below.
pub fn scrim(look: &Look, key: impl Into<String>) -> El {
    look.darkens(rune::col().key(key.into()))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .items_center()
        .fill(look.smoke())
}

/// From the top of the window to whatever opens over it, as a share of its height, and at most.
const ABOVE: f32 = 0.1;
const ABOVE_MOST: f32 = 104.0;

/// The room at the edges of a dialog in the manner of Windows, as it is seen.
const ROOM: f32 = 24.0;
/// The least width of a button in a foot, in the manner of Windows.
const BUTTON: f32 = 88.0;
/// A dialog of Windows up to this wide has buttons that share its foot: in a wider one they would
/// be too long.
const SHARED: f32 = 540.0;
/// As many buttons share it. More are only as wide as they have to be.
const SHARING: usize = 3;
/// About as wide as a letter of what a button says.
const LETTER: f32 = 7.5;

/// The least room for what keys do, beside the buttons.
const HINT: f32 = 140.0;

/// The most a dialog takes for a list, however long that is.
const LONG: f32 = 600.0;

/// `panel` as a sheet over the whole window, shaded. The top edge of everything that opens is at
/// the same place and stays there: a panel grows and shrinks at its foot, and one that takes the
/// place of another starts where that one did.
pub(crate) fn stand(look: &Look, key: &str, panel: El) -> El {
    let panel = look.float(panel, style::SHEET).clip_soft(0.0);
    let panel = look.grows(panel);
    let above = rune::el().h_frac(ABOVE).max_h(ABOVE_MOST).shrink_by(0.0);
    let behind = scrim(look, format!("{key}/scrim"));
    // The search of macOS opens over a screen that stays as light as it was.
    let behind = if look.is_mac() {
        behind.fill(Color::TRANSPARENT)
    } else {
        behind
    };
    behind
        .px(16.0)
        .pb(16.0)
        .child(above)
        .child(panel.max_w_full().shrink().min_h(0.0))
}

/// The same in the middle of the window, as dialogs of Windows are.
fn stand_in_middle(look: &Look, key: &str, panel: El) -> El {
    let panel = look.float(panel, style::SHEET).clip_soft(0.0);
    let panel = look.grows(panel);
    scrim(look, format!("{key}/scrim"))
        .padding(16.0)
        .justify_center()
        .child(panel.max_w_full().shrink().min_h(0.0))
}

/// `window`, which is drawn like a window of its own, over the window it belongs to, with corners of
/// `corner` points and the shadow of a window.
pub fn as_window(look: &Look, key: &str, window: El, corner: f32) -> El {
    let window = look.window_ground(window, corner).clip_soft(0.0);
    scrim(look, format!("{key}/scrim"))
        .padding(16.0)
        .justify_center()
        .fill(Color::TRANSPARENT)
        .child(look.grows(window).max_w_full().shrink().min_h(0.0))
}

/// How large the place for the hand at the least is.
const HIT: f32 = 24.0;

/// The round button that closes a window of macOS, `side` points wide. Its cross is seen while the
/// pointer is there.
pub fn closing_light(look: &Look, key: &str, side: f32) -> El {
    let ink = maia_theme::closing_light(&look.colors);
    let cross = rune::icon(&icons::X, side * 0.72).color(Color::BLACK.alpha(0.6));
    let light = rune::row()
        .size(side, side)
        .center()
        .radius(side / 2.0)
        .fill(ink)
        .child(cross.group_opacity(0.0, 1.0));
    // More than is seen of it can be pressed.
    let button = rune::row()
        .key(key.to_owned())
        .size(HIT, HIT)
        .ml((side - HIT) / 2.0)
        .mr((side - HIT) / 2.0)
        .mt((side - HIT) / 2.0)
        .mb((side - HIT) / 2.0)
        .center()
        .radius(HIT / 2.0)
        .role("button")
        .label("Close")
        .hover_group()
        .child(light);
    look.takes_keys(button)
}

/// The sign of the program, which an alert of macOS has in place of any other.
#[derive(Default)]
pub enum Stamp {
    /// It has none: the alert shows the sign of what it is about.
    #[default]
    None,
    /// This one.
    Sign(El),
    /// The window is too low for any sign.
    NoRoom,
}

/// A dialog: what it is, what is in it, and what can be done.
pub struct Dialog<'a> {
    look: &'a Look,
    key: String,
    title: String,
    about: String,
    icon: Option<&'static Icon>,
    sign: Option<El>,
    stamp: Stamp,
    width: f32,
    height: Option<f32>,
    alert: bool,
    flush: bool,
    head: Vec<El>,
    body: Vec<El>,
    hint: Option<El>,
    foot: Vec<El>,
}

impl<'a> Dialog<'a> {
    /// A dialog called `title`.
    pub fn new(look: &'a Look, key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            look,
            key: key.into(),
            title: title.into(),
            about: String::new(),
            icon: None,
            sign: None,
            stamp: Stamp::None,
            width: 460.0,
            height: None,
            alert: false,
            flush: false,
            head: Vec::new(),
            body: Vec::new(),
            hint: None,
            foot: Vec::new(),
        }
    }

    /// A line under the title.
    #[must_use]
    pub fn about(mut self, words: impl Into<String>) -> Self {
        self.about = words.into();
        self
    }

    /// A sign before the title.
    #[must_use]
    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The same drawn some other way: a picture of what the dialog is about.
    #[must_use]
    pub fn sign(mut self, sign: El) -> Self {
        self.sign = Some(sign);
        self
    }

    /// The sign of the program over what is asked. Nothing that has parts of its own shows it.
    #[must_use]
    pub fn stamp(mut self, stamp: Stamp) -> Self {
        self.stamp = stamp;
        self
    }

    /// How wide it is where the window has the room, 460 without this.
    #[must_use]
    pub fn width(mut self, points: f32) -> Self {
        self.width = points;
        self
    }

    /// As high as this where the window has the room, whatever is in it: for one whose parts take
    /// each other's place. Else it is as high as what is in it.
    #[must_use]
    pub fn height(mut self, points: f32) -> Self {
        self.height = Some(points);
        self
    }

    /// Something is lost by going on: a press beside it does not close it.
    #[must_use]
    pub fn alert(mut self) -> Self {
        self.alert = true;
        self
    }

    /// What is in it reaches its edges and scrolls by itself.
    #[must_use]
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// Buttons beside the title.
    #[must_use]
    pub fn head(mut self, buttons: impl IntoIterator<Item = El>) -> Self {
        self.head.extend(buttons);
        self
    }

    /// What is in it.
    #[must_use]
    pub fn body(mut self, parts: impl IntoIterator<Item = El>) -> Self {
        self.body.extend(parts);
        self
    }

    /// What keys do, beside the buttons. In the manner of Windows those have the whole foot, and it
    /// is below the line under the title.
    #[must_use]
    pub fn hint(mut self, hint: Option<El>) -> Self {
        self.hint = hint;
        self
    }

    /// The buttons at its foot, from the left. A [`rune::spacer`] parts them.
    #[must_use]
    pub fn foot(mut self, buttons: impl IntoIterator<Item = El>) -> Self {
        self.foot.extend(buttons);
        self
    }

    /// The element, over the whole window. `close` runs on Escape and on the button at its corner.
    pub fn el<S: 'static>(self, close: impl Fn(&mut S, &mut Tx) + Clone + 'static) -> El {
        let look = self.look;
        let c = &look.colors;
        if look.is_mac() && !self.flush {
            return mac::el(self, close);
        }
        let (dismiss, at_corner) = (close.clone(), close);
        let about =
            (!self.about.is_empty()).then(|| words(self.about, style::TEXT, c.quiet).max_lines(3));
        // A question is read to its end. What fills its sheet has counted on one line.
        let title = look.title();
        let name = if self.flush {
            line(self.title.clone(), title, c.ink)
        } else {
            words(self.title.clone(), title, c.ink).max_lines(3)
        };
        let head = if about.is_some() {
            rune::row().items_start()
        } else {
            rune::row().items_center()
        };
        let (below, beside) = if look.is_windows() {
            (self.hint, None)
        } else {
            (None, self.hint)
        };
        let title = rune::col()
            .grow(1.0)
            .min_w(0.0)
            .gap(if look.is_windows() { 8.0 } else { 1.0 })
            .child(name.role("heading"))
            .children(about)
            .children(below);
        let shut = IconButton::new(look, format!("{}/close", self.key), &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .on_press(move |state: &mut S, tx: &mut Tx| at_corner(state, tx))
            .el();
        // On the middle of the first line of the title.
        let icon = self.icon.map(|icon| {
            let sign = rune::icon(icon, 18.0).color(c.quiet);
            // In the middle of the title's line, whatever follows below it.
            rune::row().h(24.0).items_center().child(sign)
        });
        let sign = self.sign.or(icon).map(|sign| {
            if look.is_windows() {
                let high = look.title().line_height;
                rune::row().min_h(high).items_center().child(sign)
            } else {
                sign
            }
        });
        let is_roomy = look.is_windows() && !self.flush;
        let empty = self.body.is_empty();
        let head = if is_roomy {
            // The button at the corner is as far from both edges, and gives the title no room.
            let room = look.seen(ROOM);
            let shut = shut.mt(-look.seen(8.0)).mr(-look.seen(8.0));
            head.px(room)
                .pt(room)
                .pb(if empty { room } else { look.seen(12.0) })
                .children(sign)
                .child(title)
                .children(self.head)
                .child(shut)
        } else {
            head.pl(20.0)
                .pr(12.0)
                .pt(14.0)
                .pb(if empty { 16.0 } else { 10.0 })
                .children(sign)
                .child(title)
                .children(self.head)
                .child(shut)
        };
        let head = head.w_full().gap(10.0);
        // A press beside one that is answered with buttons does nothing: what was typed and chosen
        // in it would be gone.
        let is_answered = self.alert || !self.foot.is_empty();
        // It has the room that the buttons leave. Its end is cut before one of them goes to another
        // line, but not its keys.
        let beside = beside.map(|hint| hint.w(0.0).grow(1.0).min_w(HINT));
        let buttons = beside.into_iter().chain(self.foot).collect();
        let mut panel = rune::col()
            .key(self.key.clone())
            .w(self.width)
            .role(if self.alert { "alertdialog" } else { "dialog" })
            .label(self.title)
            .modal_tx(!is_answered, move |state: &mut S, tx: &mut Tx| {
                dismiss(state, tx);
            })
            .child(head.instant_changes())
            .children(body(look, self.body, self.flush).map(El::instant_changes))
            .children(foot(look, buttons, self.width, self.flush).map(El::instant_changes));
        panel = match self.height {
            Some(height) => panel.h(height),
            None if self.flush => panel.max_h(LONG),
            None => panel,
        };
        if look.is_windows() {
            stand_in_middle(look, &self.key, panel)
        } else {
            stand(look, &self.key, panel)
        }
    }
}

/// What is between the head and the foot. It goes to the edges when it is `flush`, and has room
/// around it and moves under the pointer's wheel otherwise.
fn body(look: &Look, parts: Vec<El>, flush: bool) -> Option<El> {
    let body = rune::col().w_full().shrink().min_h(0.0);
    if flush {
        return Some(body.grow(1.0).children(parts));
    }
    let [beside, below] = if look.is_windows() {
        [look.seen(ROOM); 2]
    } else {
        [20.0, 16.0]
    };
    let inside = rune::col()
        .w_full()
        .px(beside)
        // Room for the ring around a field that has the keyboard.
        .pt(2.0)
        .pb(below)
        .gap(12.0);
    (!parts.is_empty()).then(|| {
        body.scroll(ScrollSpec::default())
            .child(inside.children(parts))
    })
}

/// The buttons at the end, under a line.
fn foot(look: &Look, buttons: Vec<El>, wide: f32, flush: bool) -> Option<El> {
    if buttons.is_empty() {
        return None;
    }
    let row = rune::row().w_full().gap(8.0).items_center();
    let row = if look.is_windows() {
        // Below what goes to the edges it does nearly so too.
        let room = look.seen(if flush { 16.0 } else { ROOM });
        windows_foot(look, row, buttons, [wide, room])
    } else {
        // The last button ends where what is above it does.
        row.flex_wrap()
            .px(if flush { 16.0 } else { 20.0 })
            .py(12.0)
            .justify_end()
            .children(buttons)
    };
    Some(rune::col().w_full().child(hairline(look)).child(row))
}

/// `row` with `parts` in the manner of Windows, on a ground of their own: the main button first and
/// the one that does nothing last. Where there is nothing but a few buttons they share the whole
/// width, and one by itself has the right half of it. Else they are at the end.
fn windows_foot(look: &Look, row: El, parts: Vec<El>, [wide, room]: [f32; 2]) -> El {
    let round = look.corner(style::SHEET);
    let row = row
        .fill(look.colors.desk)
        .corners([0.0, 0.0, round, round])
        .px(room);
    // Every button has a label. What only parts them has none, and holds nothing.
    let is_button = |part: &El| part.label_ref().is_some();
    let is_gap = |part: &El| !is_button(part) && part.text.is_none() && part.children.is_empty();
    let count = parts.iter().filter(|part| is_button(part)).count();
    let share = (wide - 2.0 * room) / count.max(2) as f32 - 8.0;
    let has_room = |part: &El| {
        let letters = part.label_ref().map_or(0, |label| label.chars().count());
        letters as f32 * LETTER + 24.0 <= share
    };
    let is_shared = wide <= SHARED
        && count <= SHARING
        && parts
            .iter()
            .all(|part| is_gap(part) || is_button(part) && has_room(part));
    if is_shared {
        let buttons = parts.into_iter().filter(is_button).collect();
        let half = (count == 1).then(rune::spacer);
        let buttons = main_first(buttons).into_iter();
        let buttons = buttons.map(|part| part.w(0.0).grow(1.0));
        return row.py(room).children(half).children(buttons);
    }
    let mut before = parts;
    let last = before.iter().rposition(|part| !is_button(part));
    let buttons = main_first(before.split_off(last.map_or(0, |last| last + 1)));
    let buttons = buttons.into_iter().map(|part| part.min_w(BUTTON));
    row.flex_wrap()
        .py(look.seen(16.0))
        .justify_end()
        .children(before)
        .children(buttons)
}

/// `buttons`, whose last is the main one, in the order of Windows.
fn main_first(mut buttons: Vec<El>) -> Vec<El> {
    buttons.reverse();
    buttons.sort_by_key(|part| matches!(part.label_ref(), Some("Cancel" | "Close" | "Back")));
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Style;

    fn look(style: Style) -> Look {
        Look {
            style,
            ..Look::new(maia_theme::by_id("Day").colors())
        }
    }

    fn button(name: &str) -> El {
        rune::row().role("button").label(name)
    }

    /// What the buttons of a foot say, from the left; nothing for what is none.
    fn said(foot: &El) -> Vec<Option<&str>> {
        foot.children.iter().map(El::label_ref).collect()
    }

    fn laid(style: Style, parts: Vec<El>, wide: f32) -> El {
        let mut foot = foot(&look(style), parts, wide, false).expect("there are buttons");
        foot.children.pop().expect("they are in a row")
    }

    #[test]
    fn the_main_button_is_first_on_windows_and_the_way_out_last() {
        let parts = || vec![button("Cancel"), button("Don't Save"), button("Save")];
        let names = |style| {
            let row = laid(style, parts(), 440.0);
            said(&row)
                .into_iter()
                .flatten()
                .map(str::to_owned)
                .collect()
        };
        let own: Vec<String> = names(Style::Own);
        assert_eq!(own, ["Cancel", "Don't Save", "Save"]);
        let windows: Vec<String> = names(Style::Windows);
        assert_eq!(windows, ["Save", "Don't Save", "Cancel"]);
    }

    #[test]
    fn one_button_has_the_half_at_the_right_and_nothing_is_lost_beside_words() {
        let alone = laid(Style::Windows, vec![button("Close")], 440.0);
        assert_eq!(said(&alone), [None, Some("Close")]);
        let words = rune::text("3 of 4");
        let beside = laid(
            Style::Windows,
            vec![words, button("Cancel"), button("Go")],
            440.0,
        );
        assert_eq!(said(&beside), [None, Some("Go"), Some("Cancel")]);
        let many = ["a", "b", "c", "d"].map(button).to_vec();
        assert_eq!(laid(Style::Windows, many, 440.0).children.len(), 4);
        // Too long to share the width, they are as wide as what they say.
        let long = vec![button("Cancel"), button("Quit Without Saving Anything")];
        let long = laid(Style::Windows, long, 300.0);
        assert_eq!(
            said(&long),
            [Some("Quit Without Saving Anything"), Some("Cancel")]
        );
    }

    #[test]
    fn the_smoke_of_windows_is_as_light_in_the_dark() {
        for dark in ["Day", "Night"] {
            let colors = maia_theme::by_id(dark).colors();
            let mut look = Look::new(colors);
            assert_eq!(look.smoke(), colors.shade);
            look.style = Style::Windows;
            assert_eq!(look.smoke(), Color::BLACK.alpha(0.3));
        }
    }
}
