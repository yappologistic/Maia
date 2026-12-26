//! What a view has to know to draw itself.

use maia_theme::Colors;
use rune::{Color, El, Spring, Transition};

use crate::style;

/// Colours and choices, made once whenever one of them changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The colours of the theme.
    pub colors: Colors,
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
            round: true,
            still: false,
            tooltips: true,
            grounded: false,
            room: 1.0,
        }
    }

    /// `points` where corners are round, else none.
    pub fn corner(&self, points: f32) -> f32 {
        if self.round { points } else { 0.0 }
    }

    /// The height of a row with one line of text.
    pub fn row(&self) -> f32 {
        (28.0 * self.room).round().max(20.0)
    }

    /// The curve of what answers the hand.
    pub fn quick(&self) -> Spring {
        if self.still {
            Spring::NONE
        } else {
            style::QUICK
        }
    }

    /// The curve of what comes and goes.
    pub fn calm(&self) -> Spring {
        if self.still {
            Spring::NONE
        } else {
            style::CALM
        }
    }

    /// How a menu comes: from a little smaller, and gone at once.
    pub fn pops(&self) -> Transition {
        if self.still {
            return Transition::none();
        }
        let come = Transition::opacity().combined(Transition::offset(0.0, -4.0));
        Transition::asymmetric(come, Transition::opacity())
    }

    /// `el` as something that floats over the window: its ground, its edge and its shadow.
    pub fn float(&self, el: El, corner: f32) -> El {
        let c = &self.colors;
        el.fill(c.raised)
            .radius(self.corner(corner))
            .border(1.0, c.edge)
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
        el.hover_fill(on(c.hover))
            .press_fill(on(c.press))
            .motion(self.quick())
            .focus_ring(2.0, 1.0, c.accent)
            .focusable(true)
            .press_on_return()
    }

    /// Text that says what `el` is once the pointer rests on it, and to a screen reader always.
    pub fn told(&self, el: El, what: &str, keys: &[String]) -> El {
        let el = el.label(what);
        if !self.tooltips {
            return el;
        }
        let el = el.help(what);
        if keys.is_empty() {
            el
        } else {
            el.help_keys(keys.iter().map(String::as_str))
        }
    }
}

/// `over`, which may let light through, on `ground`.
pub(crate) fn laid(over: Color, ground: Color) -> Color {
    ground.mix(over.alpha(1.0), over.a)
}
