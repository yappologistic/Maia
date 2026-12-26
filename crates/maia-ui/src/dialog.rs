//! What is asked and shown over the window.

use rune::{El, Icon, ScrollSpec, Tx};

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
        .transition(rune::Transition::opacity())
        .motion(look.calm())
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

    /// As high as this where the window has the room, whatever is in it.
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
        let about_is_none = self.about.is_empty();
        let about =
            (!self.about.is_empty()).then(|| words(self.about, style::TEXT, c.quiet).max_lines(3));
        // A question is read to its end. What fills its sheet has counted on one line.
        let name = if self.flush {
            line(self.title.clone(), style::TITLE, c.ink)
        } else {
            words(self.title.clone(), style::TITLE, c.ink).max_lines(3)
        };
        let title = rune::col()
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .child(name.role("heading"))
            .children(about);
        let shut = IconButton::new(look, format!("{}/close", self.key), &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .on_press(move |state: &mut S, tx: &mut Tx| at_corner(state, tx))
            .el();
        let head = if about_is_none {
            rune::row().items_center()
        } else {
            rune::row().items_start()
        };
        let head = head
            .w_full()
            .pl(20.0)
            .pr(12.0)
            .pt(14.0)
            .pb(if self.body.is_empty() { 16.0 } else { 10.0 })
            .gap(10.0)
            .children(self.sign)
            .child(title)
            .children(self.head)
            .child(shut);
        let body = rune::col().w_full().shrink().min_h(0.0);
        let body = if self.flush {
            Some(body.grow(1.0).children(self.body))
        } else if self.body.is_empty() {
            None
        } else {
            let inside = rune::col()
                .w_full()
                .px(20.0)
                // Room for the ring around a field that has the keyboard.
                .pt(2.0)
                .pb(16.0)
                .gap(12.0)
                .children(self.body);
            Some(body.scroll(ScrollSpec::default()).child(inside))
        };
        let foot = (!self.foot.is_empty()).then(|| {
            let buttons = rune::row()
                .w_full()
                .flex_wrap()
                .px(16.0)
                .py(12.0)
                .gap(8.0)
                .items_center()
                .justify_end()
                .children(self.foot);
            rune::col().w_full().child(hairline(look)).child(buttons)
        });
        let mut panel = rune::col()
            .key(self.key.clone())
            .w(self.width)
            .max_w_full()
            .max_h_full()
            .role(if self.alert { "alertdialog" } else { "dialog" })
            .label(self.title)
            .modal_tx(!self.alert, move |state: &mut S, tx: &mut Tx| {
                dismiss(state, tx);
            })
            .child(head)
            .children(body)
            .children(foot);
        if let Some(height) = self.height {
            panel = panel.h(height);
        }
        let panel = look.float(panel, style::SHEET).clip_soft(0.0);
        scrim(look, format!("{}/scrim", self.key))
            .justify_center()
            .padding(24.0)
            .child(panel)
    }
}
