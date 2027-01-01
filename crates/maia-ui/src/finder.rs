//! A sheet to find something in: a field, what it finds, and what can be done with it.

use rune::{El, Tx};

use crate::dialog::stand;
use crate::look::Look;
use crate::show::{hairline, key_caps, line};
use crate::style;

/// The height a list can have before it scrolls.
const LIST: f32 = 440.0;

/// A sheet as high as what it found. What is typed in its field says what is in the list.
pub struct Finder<'a> {
    look: &'a Look,
    key: String,
    label: String,
    width: f32,
    list: Bound,
    title: Option<String>,
    field: El,
    bar: Vec<El>,
    body: Vec<El>,
    foot: Vec<El>,
}

/// How high a list is.
#[derive(Clone, Copy)]
enum Bound {
    Most(f32),
    Always(f32),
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
            list: Bound::Most(LIST),
            title: None,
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

    /// How high the list can be before it scrolls, 440 without this.
    #[must_use]
    pub fn most(mut self, points: f32) -> Self {
        self.list = Bound::Most(points);
        self
    }

    /// The list is as high as this whatever is in it, for one with something beside it.
    #[must_use]
    pub fn always(mut self, points: f32) -> Self {
        self.list = Bound::Always(points);
        self
    }

    /// What it is for, over the field, where the field does not say it.
    #[must_use]
    pub fn title(mut self, title: Option<String>) -> Self {
        self.title = title;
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
            .h(if look.is_mac() { 56.0 } else { 52.0 })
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
        let title = self.title.map(|title| {
            line(title, style::SECTION, look.colors.ink)
                .role("heading")
                .px(18.0)
                .pt(14.0)
        });
        let body = (!self.body.is_empty()).then(|| {
            let list = rune::col().w_full().shrink().min_h(0.0);
            match self.list {
                Bound::Most(points) => list.max_h(points),
                Bound::Always(points) => list.h(points),
            }
            .child(parting(look))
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
            rune::col().w_full().child(parting(look)).child(parts)
        });
        let panel = rune::col()
            .key(self.key.clone())
            .w(self.width)
            .role("dialog")
            .label(self.label)
            .modal_tx(true, close)
            .children(title.map(El::instant_changes))
            .child(field.instant_changes())
            .children(bar.map(El::instant_changes))
            .children(body.map(El::instant_changes))
            .children(foot.map(El::instant_changes));
        stand(look, &self.key, panel)
    }
}

/// The line between two parts of it, which ends before the edges in Spotlight.
fn parting(look: &Look) -> El {
    if look.is_mac() {
        rune::col().w_full().px(12.0).child(hairline(look))
    } else {
        hairline(look)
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
