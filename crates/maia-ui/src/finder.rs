//! A sheet to find something in: a field, what it finds, and what can be done with it.

use rune::{El, Tx};

use crate::dialog::scrim;
use crate::look::Look;
use crate::show::{hairline, key_caps, line};
use crate::style;

/// From the top of the window to the sheet. It stays there while the list below grows.
const TOP: f32 = 56.0;

/// A sheet near the top of the window. What is typed in its field says what is in the list.
pub struct Finder<'a> {
    look: &'a Look,
    key: String,
    label: String,
    width: f32,
    height: Option<f32>,
    top: f32,
    field: El,
    bar: Vec<El>,
    body: Vec<El>,
    foot: Vec<El>,
}

impl<'a> Finder<'a> {
    /// A sheet called `label` around `field`, which is [bare](crate::TextField::bare) and
    /// [large](crate::TextField::large).
    pub fn new(
        look: &'a Look,
        key: impl Into<String>,
        label: impl Into<String>,
        field: El,
    ) -> Self {
        Self {
            look,
            key: key.into(),
            label: label.into(),
            width: 640.0,
            height: None,
            top: TOP,
            field,
            bar: Vec::new(),
            body: Vec::new(),
            foot: Vec::new(),
        }
    }

    /// How wide it is where the window has the room, 640 without this.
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

    /// How far from the top of the window it is.
    #[must_use]
    pub fn top(mut self, points: f32) -> Self {
        self.top = points;
        self
    }

    /// Choices between the field and the list.
    #[must_use]
    pub fn bar(mut self, parts: impl IntoIterator<Item = El>) -> Self {
        self.bar.extend(parts);
        self
    }

    /// What is found. It reaches the edges and scrolls by itself.
    #[must_use]
    pub fn body(mut self, parts: impl IntoIterator<Item = El>) -> Self {
        self.body.extend(parts);
        self
    }

    /// The line at the foot, from the left. A [`rune::spacer`] parts it.
    #[must_use]
    pub fn foot(mut self, parts: impl IntoIterator<Item = El>) -> Self {
        self.foot.extend(parts);
        self
    }

    /// The element, over the whole window. `close` runs on Escape and on a press beside it.
    pub fn el<S: 'static>(self, close: impl Fn(&mut S, &mut Tx) + 'static) -> El {
        let look = self.look;
        let field = rune::row()
            .w_full()
            .h(52.0)
            .pl(18.0)
            .pr(12.0)
            .items_center()
            .child(self.field.grow(1.0));
        let bar = (!self.bar.is_empty()).then(|| {
            rune::row()
                .w_full()
                .px(12.0)
                .pb(10.0)
                .gap(8.0)
                .flex_wrap()
                .items_center()
                .children(self.bar)
        });
        let body = (!self.body.is_empty()).then(|| {
            rune::col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .child(hairline(look))
                .children(self.body)
        });
        let foot = (!self.foot.is_empty()).then(|| {
            let parts = rune::row()
                .w_full()
                .min_h(36.0)
                .px(18.0)
                .gap(14.0)
                .items_center()
                .children(self.foot);
            rune::col().w_full().child(hairline(look)).child(parts)
        });
        let mut panel = rune::col()
            .key(self.key.clone())
            .w(self.width)
            .max_w_full()
            .max_h_full()
            .role("dialog")
            .label(self.label)
            .modal_tx(true, close)
            .child(field)
            .children(bar)
            .children(body)
            .children(foot);
        if let Some(height) = self.height {
            panel = panel.h(height);
        }
        let panel = look.float(panel, style::SHEET).clip_soft(0.0);
        scrim(look, format!("{}/scrim", self.key))
            .px(16.0)
            .pt(self.top)
            .pb(24.0)
            .child(panel)
    }
}

/// "Enter Open": what a key does, for the foot of a sheet.
pub fn hint(look: &Look, keys: &[&str], does: &str) -> El {
    let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
    rune::row()
        .gap(6.0)
        .items_center()
        .child(key_caps(look, &keys))
        .child(line(does, style::META, look.colors.quiet))
}
