//! Cards to choose from, each with a picture of what it does.

use std::path::Path;
use std::rc::Rc;

use maia_ui::{Look, line, style};
use rune::{El, Tx};

use crate::app::App;
use crate::files::sign;

/// The least width of a card.
const CARD: f32 = 150.0;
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

/// One of a few things to choose.
pub struct Card {
    pub picture: El,
    pub name: &'static str,
    /// A few words about it, or none.
    pub about: &'static str,
    pub is_chosen: bool,
}

impl Card {
    /// The card, `wide` points wide, without what a press does.
    fn el(self, look: &Look, key: String, wide: f32) -> El {
        let c = &look.colors;
        let (edge, line_color) = if self.is_chosen {
            (2.0, c.accent)
        } else {
            (1.0, c.line)
        };
        let has_more = !self.about.is_empty();
        let card = rune::col()
            .key(key)
            .w(wide)
            .role("radio")
            .label(if has_more {
                format!("{}. {}", self.name, self.about)
            } else {
                self.name.to_owned()
            })
            .checked(self.is_chosen)
            .focus_selected(self.is_chosen)
            .radius(look.corner(style::MENU))
            .border(edge, line_color);
        // Cards of Windows have a ground of their own and small corners.
        let card = if look.is_windows() {
            card.radius(look.corner(style::CONTROL))
        } else {
            card
        };
        let about = has_more.then(|| line(self.about, style::META, c.quiet));
        let words = rune::col().w_full().px(12.0).py(8.0);
        let words = words.child(line(self.name, look.label(), c.ink));
        let ground = look.is_windows().then_some(c.raised);
        look.answers(card, ground)
            .child(self.picture.w_full().a11y_hidden())
            .child(words.children(about))
    }
}

/// Cards side by side, of which one is chosen. `point` gets the one that the hand is at, and
/// nothing once it has left.
pub fn choices(
    app: &App,
    key: &str,
    label: &str,
    room: f32,
    cards: Vec<Card>,
    choose: impl Fn(&mut App, usize) + 'static,
    point: Option<fn(&mut App, Option<usize>)>,
) -> El {
    let choose = Rc::new(choose);
    let count = cards.len();
    let fit = (((room + GAP) / (CARD + GAP)).max(1.0) as usize).min(count.max(1));
    let wide = ((room + GAP) / fit as f32 - GAP).floor();
    let cards = cards.into_iter().enumerate().map(|(at, card)| {
        let choose = Rc::clone(&choose);
        let card = card
            .el(&app.look, format!("{key}/{at}"), wide)
            .on_press(move |app: &mut App, _: &mut Tx| choose(app, at));
        match point {
            Some(point) => card.on_hover_change(move |app: &mut App, over, _: &mut Tx| {
                point(app, over.then_some(at));
            }),
            None => card,
        }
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

/// The height of the pictures that show rows.
pub const ROWS: f32 = 148.0;

/// A few rows as they are with text of `size` and `between` as much room as usual.
pub fn rows(app: &App, size: f32, between: f32) -> El {
    let look = &app.look;
    // The window itself is drawn in the size that is set.
    let share = size / app.settings.font_size.max(1.0);
    let rows = [("Documents", true), ("Pictures", true), ("notes.md", false)];
    let rows = rows.map(|(name, folder)| {
        let font = rune::TextStyle::new(style::TEXT.size * share, 400.0);
        rune::row()
            .h(28.0 * between * share)
            .gap(8.0 * share)
            .items_center()
            .child(sign(look, Path::new(name), folder, 16.0 * share))
            .child(line(name, font, look.colors.ink))
    });
    rune::col().h(ROWS).px(18.0).justify_center().children(rows)
}

/// A list with the hidden files in it or without.
pub fn listed(app: &App, hidden: bool) -> El {
    let look = &app.look;
    let all = [
        (".cache", true),
        (".config", true),
        ("Documents", true),
        ("Pictures", true),
        (".profile", false),
        ("notes.md", false),
    ];
    let rows = all
        .iter()
        .filter(|(name, _)| hidden || !name.starts_with('.'));
    let rows = rows.map(|(name, folder)| {
        let row = rune::row()
            .h(24.0)
            .gap(8.0)
            .items_center()
            .child(sign(look, Path::new(name), *folder, 16.0))
            .child(line(*name, style::TEXT, look.colors.ink));
        // As lists have them.
        if name.starts_with('.') {
            row.opacity(0.6)
        } else {
            row
        }
    });
    rune::col().h(172.0).px(18.0).pt(14.0).children(rows)
}
