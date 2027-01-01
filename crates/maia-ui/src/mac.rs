//! What macOS 26 draws, measured there: heights, corners and shares of black or white. The parts
//! ask [`Look`] for it, and only in the style of macOS.

use maia_glass::{Environment, Glass};
use rune::{Color, El, Shadow, TextStyle};

use crate::look::Look;
use crate::style;

/// The height of a control: in a row of a window, and in the foot of a dialog, where it is large.
pub(crate) const REGULAR: f32 = 24.0;
pub(crate) const BIG: f32 = 28.0;
/// The corners of a control and of what is in one, of a row, of a menu, and of what stands over the
/// window as one of its own.
pub(crate) const CONTROL: f32 = 6.0;
pub(crate) const TINY: f32 = 4.0;
pub(crate) const BOX: f32 = 5.0;
pub(crate) const ROW: f32 = 7.0;
pub(crate) const MENU: f32 = 13.0;
pub(crate) const SHEET: f32 = 26.0;
/// A bar at the edge of a list at rest and under the pointer.
pub(crate) const SCROLL: [f32; 2] = [7.0, 11.0];

/// The text of the system: what is read and pressed, the same as a heading, and what is said beside.
pub(crate) const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(16.0);
pub(crate) const HEADLINE: TextStyle = TextStyle::new(13.0, 700.0).lh(16.0);
pub(crate) const TITLE: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
pub(crate) const PAGE: TextStyle = TextStyle::new(22.0, 700.0).lh(26.0);

/// How much black, or white in the dark, is in the ground of a control: usually, and where more
/// contrast is wanted.
type Share = ([f32; 2], [f32; 2]);
const REST: Share = ([0.075, 0.078], [0.173, 0.175]);
const PRESSED: Share = ([0.165, 0.171], [0.46, 0.42]);
const OFF: Share = ([0.039, 0.035], [0.09, 0.088]);
/// The way of a slider and a switch that is off, and a box that is not ticked.
const TRACK: Share = ([0.1, 0.096], [0.35, 0.3]);
/// Under a card of rows that belong together.
const CARD: Share = ([0.04, 0.05], [0.06, 0.07]);
/// Under the place that is shown, in a list that does not have the keyboard, and in the sidebar.
const RESTING: Share = ([0.137, 0.177], [0.22, 0.25]);
const PLACE: Share = ([0.045, 0.078], [0.15, 0.15]);
/// The line around a field.
const FRAME: Share = ([0.09, 0.09], [0.65, 0.64]);
/// The line around a control where more contrast is wanted.
const OUTLINE: f32 = 0.82;

/// Under something that destroys, at rest and pressed.
const HARM: [f32; 2] = [0.25, 0.35];
/// What becomes of the accent when it is pressed.
const DARKER: f32 = 0.1;

/// What glass is under: how large its shadow is, and whether it is there to be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// The sidebar and other panels beside the content.
    Panel,
    /// A group of buttons in a bar, or one alone.
    Bar,
    /// A menu, a card that hangs on something.
    Menu,
    /// A dialog and all else that stands over the window.
    Dialog,
}

/// The states of a ground that is pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ground {
    pub rest: Color,
    pub pressed: Color,
    pub off: Color,
    pub ink: Color,
}

impl Look {
    fn over(&self, share: Share) -> Color {
        let (usual, strong) = share;
        let of = if self.colors.strong { strong } else { usual };
        let [light, dark] = of;
        if self.colors.dark {
            Color::WHITE.alpha(dark)
        } else {
            Color::BLACK.alpha(light)
        }
    }

    /// The ground of a button that asks for nothing.
    pub(crate) fn mac_control(&self) -> Ground {
        Ground {
            rest: self.over(REST),
            pressed: self.over(PRESSED),
            off: self.over(OFF),
            ink: self.colors.ink,
        }
    }

    /// That of the one thing to do, in the accent.
    pub(crate) fn mac_main(&self) -> Ground {
        let c = &self.colors;
        // It moves away from what is written on it, or so little that this can still be read.
        let to = if c.on_tint.luminance() > c.tint.luminance() {
            Color::BLACK
        } else {
            Color::WHITE
        };
        Ground {
            rest: c.tint,
            pressed: maia_theme::seen(to.alpha(DARKER), c.tint),
            off: c.tint.alpha(0.43),
            ink: c.on_tint,
        }
    }

    /// That of something that destroys: red words on a little of their red.
    pub(crate) fn mac_harm(&self) -> Ground {
        let c = &self.colors;
        let [rest, pressed] = HARM;
        Ground {
            rest: c.danger.alpha(rest),
            pressed: c.danger.alpha(pressed),
            off: c.danger.alpha(rest * 0.5),
            ink: c.on_own_tint(c.danger, pressed),
        }
    }

    pub(crate) fn mac_track(&self) -> Color {
        self.over(TRACK)
    }

    pub(crate) fn mac_card(&self) -> Color {
        self.over(CARD)
    }

    pub(crate) fn mac_place(&self) -> Color {
        self.over(PLACE)
    }

    pub(crate) fn mac_frame(&self) -> Color {
        self.over(FRAME)
    }

    /// The knob of a switch and of a slider, which lets a little of a dark window through.
    pub(crate) fn mac_knob(&self) -> Color {
        Color::WHITE.alpha(if self.colors.dark { 0.85 } else { 1.0 })
    }

    /// `el`, a control, with the line around it that it has where more contrast is wanted.
    pub(crate) fn mac_outlined(&self, el: El) -> El {
        if self.colors.strong {
            el.border(1.0, self.colors.ink.alpha(OUTLINE))
        } else {
            el
        }
    }

    /// `el`, which stands on `ground`. A button of macOS does not say that the pointer is over it.
    pub(crate) fn pushes(&self, el: El, ground: Ground) -> El {
        let el = el.fill(ground.rest).press_fill(ground.pressed);
        self.mac_outlined(self.takes_keys(el))
    }

    /// The same look for a list that does not have the keyboard: what is selected there is quiet in
    /// the manner of macOS. In the other styles it is this one.
    #[must_use]
    pub fn resting(&self) -> Self {
        if !self.is_mac() {
            return self.clone();
        }
        let c = &self.colors;
        let selected = maia_theme::seen(self.over(RESTING), c.sheet);
        let (dark, on) = (c.dark, [selected]);
        let read = |ink| maia_theme::readable(ink, &on, 4.5, dark);
        let colors = maia_theme::Colors {
            selected,
            on_selected: read(c.ink),
            quiet_on_selected: read(c.quiet),
            found_on_selected: read(c.accent_text),
            ..*c
        };
        Self { colors, ..*self }
    }

    /// `el` on glass, with corners of `corner` points: the one ground of all that lies over the
    /// content in the manner of macOS. Glass never lies on glass, so what is on it takes no other.
    ///
    /// Where no glass is wanted it is a solid ground with an edge.
    pub fn glass_ground(&self, el: El, pane: Pane, corner: f32) -> El {
        let c = &self.colors;
        let corner = if self.round { corner } else { 0.0 };
        if self.glass > 0.0 && !c.strong {
            let around = Environment {
                dark: c.dark,
                reduce_motion: self.still,
                strength: self.glass,
                ..Environment::default()
            };
            return Glass::regular().radius(corner).on(el, around);
        }
        let el = el.fill(c.raised).radius(corner).continuous_corners();
        // Light falls on the edge of glass, and what is below is a little darker around it.
        let rim = match (c.strong, c.dark) {
            (true, _) => c.ink.alpha(0.65),
            (false, true) => Color::WHITE.alpha(0.2),
            (false, false) => Color::BLACK.alpha(0.1),
        };
        // A line that takes no room from what is inside.
        let el = el.box_shadow(Shadow {
            spread: 1.0,
            color: rim,
            inset: true,
            ..Shadow::default()
        });
        let shadow = |share: f32| c.shadow.alpha(c.shadow.a * share);
        match pane {
            Pane::Panel | Pane::Bar => el.shadow(2.0, 12.0, shadow(0.4)),
            Pane::Menu => el
                .shadow(1.0, 3.0, shadow(0.4))
                .shadow(8.0, 24.0, shadow(0.8)),
            Pane::Dialog => el
                .shadow(2.0, 6.0, shadow(0.4))
                .shadow(18.0, 50.0, shadow(1.0)),
        }
    }

    /// The corner of something in a corner of `outer` points, `apart` from its edges: both have the
    /// same middle, so that what is between them is as wide everywhere.
    pub fn within(&self, outer: f32, apart: f32) -> f32 {
        if self.round {
            (outer - apart.max(0.0)).max(0.0)
        } else {
            0.0
        }
    }

    /// How high a button and a field are.
    pub fn high(&self) -> f32 {
        if self.is_mac() { REGULAR } else { style::HIGH }
    }
}
