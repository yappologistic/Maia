//! What a view has to know to draw itself.

use maia_theme::Colors;
pub use maia_theme::Inks;
use rune::{Color, El};

use crate::shape::Style;
use crate::show::cap;

/// Colours and choices, made once whenever one of them changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The colours of the theme.
    pub colors: Colors,
    /// In whose manner the parts are drawn.
    pub style: Style,
    /// Whether corners are round.
    pub round: bool,
    /// Whether nothing moves.
    pub still: bool,
    /// Whether pointing at something says what it is.
    pub tooltips: bool,
    /// Buttons with a ground of their own at rest.
    pub grounded: bool,
    /// Room in rows, as a multiple of the usual.
    pub room: f32,
}

impl Look {
    /// The usual choices in `colors`.
    pub fn new(colors: Colors) -> Self {
        Self {
            colors,
            style: Style::default(),
            round: true,
            still: false,
            tooltips: true,
            grounded: false,
            room: 1.0,
        }
    }

    /// `points`, or what the style has in their place, where corners are round, else none.
    pub fn corner(&self, points: f32) -> f32 {
        if self.round { self.shaped(points) } else { 0.0 }
    }

    /// The height of a row with one line of text.
    pub fn row(&self) -> f32 {
        (28.0 * self.room).round().max(20.0)
    }

    /// `el` as something that floats over the window: its ground, its edge and its shadow.
    pub fn float(&self, el: El, corner: f32) -> El {
        let c = &self.colors;
        let el = el.fill(c.raised).radius(self.corner(corner));
        if self.is_windows() {
            return self.lifted(el.border(1.0, c.line));
        }
        el.border(1.0, c.edge)
            .shadow(2.0, 6.0, c.shadow.alpha(0.5))
            .shadow(12.0, 36.0, c.shadow)
    }

    /// `el` as something that can be pressed: what lies under it when the pointer is at it, when
    /// it is pressed and when the keyboard is.
    pub fn answers(&self, el: El, ground: Option<Color>) -> El {
        let c = &self.colors;
        let on = |over: Color| ground.map_or(over, |ground| laid(over, ground));
        let el = match ground {
            Some(ground) => el.fill(ground),
            None => el,
        };
        let [hover, press] = ground
            .and_then(|ground| self.touched(ground))
            .unwrap_or_else(|| [on(c.hover), on(c.press)]);
        self.takes_keys(el.hover_fill(hover).press_fill(press))
    }

    /// `el` as something that the keyboard can be at and press.
    pub(crate) fn takes_keys(&self, el: El) -> El {
        el.focus_ring(2.0, 1.0, self.ring())
            .focusable(true)
            .press_on_return()
    }

    /// Text that says more about `el` once the pointer rests on it, when that is wanted.
    pub fn helped(&self, el: El, more: impl Into<String>) -> El {
        self.helped_with(el, more, &[])
    }

    /// The same with the keys that do it, as this system writes them.
    pub(crate) fn helped_with(&self, el: El, more: impl Into<String>, keys: &[String]) -> El {
        if self.tooltips {
            el.help(more).help_keys(keys.iter().map(|key| cap(key)))
        } else {
            el
        }
    }

    /// Text that says what `el` is once the pointer rests on it, and to a screen reader always.
    pub fn told(&self, el: El, what: &str, keys: &[String]) -> El {
        self.helped_with(el.label(what), what, keys)
    }
}

/// `over`, which may let light through, on `ground`.
pub(crate) fn laid(over: Color, ground: Color) -> Color {
    ground.mix(over.alpha(1.0), over.a)
}
