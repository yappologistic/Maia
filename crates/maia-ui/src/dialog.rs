//! What is asked and shown over the window.

use rune::{Color, El, Icon, ScrollSpec, Tx};

use crate::button::IconButton;
use crate::icons;
use crate::look::Look;
use crate::show::{hairline, line, words};
use crate::style;

/// A layer over the whole window that keeps the hand off what is below.
pub fn scrim(look: &Look, key: impl Into<String>) -> El {
    rune::col()
        .key(key.into())
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .items_center()
        .fill(look.colors.shade)
}

/// From the top of the window to whatever opens over it, as a share of its height, and at most.
const ABOVE: f32 = 0.1;
const ABOVE_MOST: f32 = 104.0;

/// The least width of a button in a foot, in the manner of Windows.
const BUTTON: f32 = 88.0;

/// The most a dialog takes for a list, however long that is.
const LONG: f32 = 600.0;

/// `panel` as a sheet over the whole window, shaded. The top edge of everything that opens is at
/// the same place and stays there: a panel grows and shrinks at its foot, and one that takes the
/// place of another starts where that one did.
pub(crate) fn stand(look: &Look, key: &str, panel: El) -> El {
    let panel = look.float(panel, style::SHEET).clip_soft(0.0);
    let above = rune::el().h_frac(ABOVE).max_h(ABOVE_MOST).shrink_by(0.0);
    scrim(look, format!("{key}/scrim"))
        .px(16.0)
        .pb(16.0)
        .child(above)
        .child(panel.max_w_full().shrink().min_h(0.0))
}

/// The same in the middle of the window, on this `ground`, as dialogs of Windows are.
fn stand_in_middle(look: &Look, key: &str, panel: El, ground: Color) -> El {
    let panel = look.float(panel, style::SHEET).fill(ground).clip_soft(0.0);
    scrim(look, format!("{key}/scrim"))
        .padding(16.0)
        .justify_center()
        .child(panel.max_w_full().shrink().min_h(0.0))
}

/// A dialog: what it is, what is in it, and what can be done.
pub struct Dialog<'a> {
    look: &'a Look,
    key: String,
    title: String,
    about: String,
    sign: Option<El>,
    width: f32,
    height: Option<f32>,
    alert: bool,
    flush: bool,
    paged: bool,
    head: Vec<El>,
    body: Vec<El>,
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
            sign: None,
            width: 460.0,
            height: None,
            alert: false,
            flush: false,
            paged: false,
            head: Vec::new(),
            body: Vec::new(),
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
    pub fn icon(self, icon: &'static Icon) -> Self {
        let sign = rune::icon(icon, 18.0).color(self.look.colors.quiet);
        // In the middle of the title's line, whatever follows below it.
        self.sign(rune::row().h(24.0).items_center().child(sign))
    }

    /// The same drawn some other way: a picture of what the dialog is about.
    #[must_use]
    pub fn sign(mut self, sign: El) -> Self {
        self.sign = Some(sign);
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

    /// It has pages of cards that say what they are. In the manner of Windows it has the ground of
    /// a window for them, and a small title.
    #[must_use]
    pub fn paged(mut self) -> Self {
        self.paged = true;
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
        let (dismiss, at_corner) = (close.clone(), close);
        let about =
            (!self.about.is_empty()).then(|| words(self.about, style::TEXT, c.quiet).max_lines(3));
        // A question is read to its end. What fills its sheet has counted on one line.
        let paged = self.paged && look.is_windows();
        let title = if paged { style::SECTION } else { look.title() };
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
        let title = rune::col()
            .grow(1.0)
            .min_w(0.0)
            .gap(if look.is_windows() { 10.0 } else { 1.0 })
            .child(name.role("heading"))
            .children(about);
        let shut = IconButton::new(look, format!("{}/close", self.key), &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .on_press(move |state: &mut S, tx: &mut Tx| at_corner(state, tx))
            .el();
        // On the middle of the first line of the title.
        let sign = self.sign.map(|sign| {
            if look.is_windows() {
                let high = look.title().line_height;
                rune::row().min_h(high).items_center().child(sign)
            } else {
                sign
            }
        });
        let head = head
            .w_full()
            .pl(20.0)
            .pr(12.0)
            .pt(14.0)
            .pb(if self.body.is_empty() { 16.0 } else { 10.0 })
            .gap(10.0)
            .children(sign)
            .child(title)
            .children(self.head)
            .child(shut);
        let mut panel = rune::col()
            .key(self.key.clone())
            .w(self.width)
            .role(if self.alert { "alertdialog" } else { "dialog" })
            .label(self.title)
            .modal_tx(!self.alert, move |state: &mut S, tx: &mut Tx| {
                dismiss(state, tx);
            })
            .child(head)
            .children(body(self.body, self.flush))
            .children(foot(look, self.foot));
        panel = match self.height {
            Some(height) => panel.h(height),
            None if self.flush => panel.max_h(LONG),
            None => panel,
        };
        if look.is_windows() {
            let ground = if paged { c.desk } else { c.raised };
            stand_in_middle(look, &self.key, panel, ground)
        } else {
            stand(look, &self.key, panel)
        }
    }
}

/// What is between the head and the foot. It goes to the edges when it is `flush`, and has room
/// around it and moves under the pointer's wheel otherwise.
fn body(parts: Vec<El>, flush: bool) -> Option<El> {
    let body = rune::col().w_full().shrink().min_h(0.0);
    if flush {
        return Some(body.grow(1.0).children(parts));
    }
    let inside = rune::col()
        .w_full()
        .px(20.0)
        // Room for the ring around a field that has the keyboard.
        .pt(2.0)
        .pb(16.0)
        .gap(12.0);
    (!parts.is_empty()).then(|| {
        body.scroll(ScrollSpec::default())
            .child(inside.children(parts))
    })
}

/// The buttons at the end, under a line.
fn foot(look: &Look, buttons: Vec<El>) -> Option<El> {
    let row = rune::row()
        .w_full()
        .flex_wrap()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .items_center()
        .justify_end();
    (!buttons.is_empty()).then(|| {
        // In the manner of Windows the buttons are about as wide as each other, on a ground of
        // their own.
        let row = if look.is_windows() {
            let round = look.corner(style::SHEET);
            let buttons = buttons.into_iter().map(|part| {
                // Every button has a label. What parts them has none, nor have words beside them.
                match part.label_ref() {
                    Some(_) => part.min_w(BUTTON),
                    None => part,
                }
            });
            row.children(buttons)
                .fill(look.colors.desk)
                .corners([0.0, 0.0, round, round])
        } else {
            row.children(buttons)
        };
        rune::col().w_full().child(hairline(look)).child(row)
    })
}
