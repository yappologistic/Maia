//! A piece of glass: its kind, its shape and what is being done to it.

use rune::{Color, El, Shadow};

use crate::Environment;
use crate::model::{AROUND_THICK, AROUND_THIN, Look, LookKind, THIN};
use crate::slot::{MARK, Slot};
use crate::sys::DRAWN;

/// What the glass is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Regular,
    Clear,
    Tinted(Color),
}

/// The outline of a piece of glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Round at both ends, as high as the element is.
    Capsule,
    /// Corners of these radii in points: top left, top right, bottom right, bottom left.
    Corners([f32; 4]),
}

/// What is being done to a piece of glass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Nothing.
    #[default]
    Rest,
    /// The pointer is over it.
    Hovered,
    /// It is held down.
    Pressed,
}

/// Pieces of glass that belong together. They take one look at what is behind them, which costs
/// less than one each, and those that come close to each other flow into one.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Group {
    number: u8,
    spacing: f32,
}

impl Group {
    /// The group with this `number`, which no other group in the window has at the same time.
    pub const fn new(number: u8) -> Self {
        Self {
            number,
            spacing: 0.0,
        }
    }

    /// Pieces nearer to each other than `points` begin to flow into one.
    pub const fn spacing(self, points: f32) -> Self {
        Self {
            spacing: points,
            ..self
        }
    }

    /// `el` as the element that all pieces of the group are in. It says so itself: the pieces name
    /// the group with [`Glass::within`].
    pub fn around(self, el: El, _around: Environment) -> El {
        el
    }
}

/// The colours that can be read on a piece of glass, whatever is behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    /// Text and signs.
    pub primary: Color,
    /// What is said beside them.
    pub secondary: Color,
}

/// A piece of glass that has not been put on an element yet.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Glass {
    kind: Kind,
    shape: Shape,
    state: State,
    group: Option<Group>,
    shadow: bool,
    bar: bool,
}

impl Glass {
    const fn of(kind: Kind) -> Self {
        Self {
            kind,
            shape: Shape::Capsule,
            state: State::Rest,
            group: None,
            shadow: true,
            bar: false,
        }
    }

    /// The glass that bars, menus, sidebars and buttons are made of.
    pub const fn regular() -> Self {
        Self::of(Kind::Regular)
    }

    /// The glass under the buttons of a toolbar. It is regular glass, but in a window behind it
    /// gets as bright as a sidebar, where other small glass does not.
    pub const fn bar() -> Self {
        Self {
            bar: true,
            ..Self::regular()
        }
    }

    /// Glass that lets more through, for controls over pictures and films.
    pub const fn clear() -> Self {
        Self::of(Kind::Clear)
    }

    /// Glass in `color`, for the one button of several that matters most.
    pub const fn tinted(color: Color) -> Self {
        Self::of(Kind::Tinted(color))
    }

    /// Round at both ends, which it is unless something else is said.
    pub const fn capsule(self) -> Self {
        Self {
            shape: Shape::Capsule,
            ..self
        }
    }

    /// With four corners of `points`.
    pub const fn radius(self, points: f32) -> Self {
        self.corners([points; 4])
    }

    /// With corners of these radii in points: top left, top right, bottom right, bottom left.
    pub const fn corners(self, points: [f32; 4]) -> Self {
        Self {
            shape: Shape::Corners(points),
            ..self
        }
    }

    /// As it looks while `state` lasts.
    pub const fn state(self, state: State) -> Self {
        Self { state, ..self }
    }

    /// As one of the pieces of `group`.
    pub const fn within(self, group: Group) -> Self {
        Self {
            group: Some(group),
            ..self
        }
    }

    /// Without the shadow it throws on what is behind it.
    pub const fn without_shadow(self) -> Self {
        Self {
            shadow: false,
            ..self
        }
    }

    #[inline]
    fn look(&self, around: Environment) -> Look {
        Look {
            kind: match self.kind {
                Kind::Regular => LookKind::Regular,
                Kind::Clear => LookKind::Clear,
                Kind::Tinted(color) => LookKind::Tinted([color.r, color.g, color.b].map(encoded)),
            },
            state: self.state,
            dark: around.dark,
            dusk: around.dark,
            active: around.active,
            bar: self.bar,
            flat: around.reduce_transparency,
            strong: around.increase_contrast,
            strength: around.strength,
        }
    }

    /// The colour it has where the ground is as light or as dark as the window.
    #[inline]
    fn usual(&self, around: Environment) -> Color {
        if !DRAWN {
            return self.plain(around);
        }
        let ground = [if around.dark { 0.12 } else { 1.0 }; 3];
        let material = self.look(around).material(THIN);
        let [r, g, b] = material
            .tone
            .over(ground, ground)
            .map(rune::color::srgb_decode);
        Color { r, g, b, a: 1.0 }
    }

    /// The colours that can be read on it.
    #[inline]
    pub fn ink(&self, around: Environment) -> Ink {
        let light = match self.kind {
            Kind::Tinted(_) => self.usual(around).luminance() < READS_BLACK,
            Kind::Regular | Kind::Clear => around.dark,
        };
        let ink = if light { grey(255) } else { grey(0) };
        // A colour may lie halfway between black and white, where only all of the ink is enough
        let primary = match self.kind {
            Kind::Tinted(_) => 1.0,
            // Dark glass of a window behind lets more colour through
            _ if light && !around.active => 0.9,
            Kind::Regular | Kind::Clear => 0.85,
        };
        Ink {
            primary: ink.alpha(primary),
            secondary: ink.alpha(if around.increase_contrast { 0.75 } else { 0.6 }),
        }
    }

    /// `el` with this glass as its ground. Everything else about `el` stays as it is.
    #[inline]
    pub fn on(&self, el: El, around: Environment) -> El {
        let el = self.shaped(el);
        if !DRAWN {
            return self.solid(el, around);
        }
        let look = self.look(around);
        let near = match self.shape {
            Shape::Capsule => AROUND_THIN,
            Shape::Corners(_) => AROUND_THICK,
        };
        let el = el
            .effect(MARK)
            .effect_data(Slot::Piece(look).packed())
            .effect_bleed(near)
            .effect_backdrop(true)
            .effect_backdrop_bounded(true)
            .effect_backdrop_coalesce(true)
            .effect_applies_opacity(true)
            .effect_fallback(self.plain(around))
            .effect_fallback_border(1.0, self.line(around));
        if self.shadow && around.active && self.kind != Kind::Clear {
            el.box_shadow(self.falls(around.dark))
        } else {
            el
        }
    }

    /// The shadow glass throws: wide, and a little below it.
    #[inline]
    fn falls(&self, dark: bool) -> Shadow {
        let share = match (self.shape, dark) {
            (Shape::Capsule, _) => 0.046,
            (Shape::Corners(_), false) => 0.061,
            (Shape::Corners(_), true) => 0.106,
        };
        Shadow {
            spread: 8.0,
            ..Shadow::core_animation(0.0, 8.0, 13.0, grey(0).alpha(share))
        }
    }

    /// The colour of glass that nothing is seen through.
    #[inline]
    fn plain(&self, around: Environment) -> Color {
        match self.kind {
            Kind::Tinted(color) => color,
            Kind::Regular | Kind::Clear => grey(if around.dark { 20 } else { 242 }),
        }
    }

    /// The line around glass of one colour.
    #[inline]
    fn line(&self, around: Environment) -> Color {
        if around.increase_contrast {
            self.ink(around).primary
        } else if around.dark {
            grey(255).alpha(0.12)
        } else {
            grey(0).alpha(0.05)
        }
    }

    #[inline]
    fn shaped(&self, el: El) -> El {
        match self.shape {
            Shape::Capsule => el.radius(HALF),
            Shape::Corners(points) => el.corners(points).continuous_corners(),
        }
    }

    /// The glass as one colour, for where nothing may be seen through it.
    #[inline]
    fn solid(&self, el: El, around: Environment) -> El {
        let ground = self.plain(around);
        let over = |share: f32| {
            let ink = if around.dark { grey(255) } else { grey(0) };
            ground.mix_premul(ink, share)
        };
        let fill = match self.state {
            State::Rest => ground,
            State::Hovered => over(0.05),
            State::Pressed => over(0.12),
        };
        let el = el.fill(fill).border(1.0, self.line(around));
        if self.shadow {
            el.box_shadow(Shadow::core_animation(0.0, 2.0, 8.0, grey(0).alpha(0.1)))
        } else {
            el
        }
    }
}

/// More than half of any element, which is as round as its ends can be.
const HALF: f32 = 9999.0;
/// Black is easier to read than white on what is brighter than this.
const READS_BLACK: f32 = 0.179;

/// A part of a colour as the screen counts it.
#[inline]
pub(crate) fn encoded(part: f32) -> f32 {
    rune::color::srgb_encode(part.clamp(0.0, 1.0))
}

/// A grey, from black at 0 to white at 255 as the screen counts.
#[inline]
fn grey(byte: u8) -> Color {
    let part = rune::color::srgb_decode(f32::from(byte) / 255.0);
    Color {
        r: part,
        g: part,
        b: part,
        a: 1.0,
    }
}
