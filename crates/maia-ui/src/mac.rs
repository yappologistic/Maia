//! What macOS 26 draws, measured there: heights, corners and shares of black or white. The parts
//! ask [`Look`] for it, and only in the style of macOS.

use std::f32::consts::PI;

use maia_glass::{Environment, Glass};
use rune::{Color, El, Shadow, Shape, TextStyle};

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
/// A line of a menu.
pub(crate) const LINE: f32 = 24.0;
pub(crate) const ROW: f32 = 7.0;
pub(crate) const MENU: f32 = 13.0;
pub(crate) const SHEET: f32 = 26.0;
/// A row of a sidebar, the corner of what is selected in a list that is inset, and how far that is
/// from the edges.
pub(crate) const SIDE: f32 = 32.0;
pub(crate) const SELECTION: f32 = 8.0;
pub(crate) const AROUND: f32 = 10.0;
/// A bar at the edge of a list at rest and under the pointer.
pub(crate) const SCROLL: [f32; 2] = [7.0, 11.0];

/// The text of the system: what is read and pressed, the same as a heading, and what is said beside.
pub(crate) const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(16.0);
pub(crate) const HEADLINE: TextStyle = TextStyle::new(13.0, 700.0).lh(16.0);
pub(crate) const TITLE: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
/// What is typed where a whole panel is about finding, as Spotlight has it.
pub(crate) const SEARCH: TextStyle = TextStyle::new(24.0, 400.0).lh(30.0);
pub(crate) const PAGE: TextStyle = TextStyle::new(22.0, 700.0).lh(26.0);

/// How much black, or white in the dark, is in the ground of a control: usually, and where more
/// contrast is wanted.
type Share = ([f32; 2], [f32; 2]);
const REST: Share = ([0.075, 0.078], [0.173, 0.175]);
const PRESSED: Share = ([0.165, 0.171], [0.46, 0.42]);
const OFF: Share = ([0.039, 0.035], [0.09, 0.088]);
/// The way of a slider and a switch that is off, and a box that is not ticked.
const TRACK: Share = ([0.1, 0.096], [0.35, 0.3]);
/// Under a card of rows that belong together, and between two of them.
const CARD: Share = ([0.031, 0.031], [0.031, 0.031]);
const PARTS: Share = ([0.049, 0.046], [0.15, 0.15]);
/// The name of a window.
const TITLED: Share = ([0.702, 0.898], [1.0, 1.0]);
/// Under what is chosen in a list that does not have the keyboard.
const RESTING: Share = ([0.137, 0.177], [0.22, 0.25]);
/// The ground of what is found first.
const FOUND: Share = ([0.103, 0.072], [0.22, 0.25]);
/// That of a place in the sidebar.
const PLACE: Share = ([0.045, 0.078], [0.15, 0.15]);
/// What lies over the accent in a box that is on.
const BOXED: Share = ([0.024, 0.024], [0.086, 0.073]);
/// What is still to go of a bar of progress, and the line below in it. More contrast changes neither.
const WAY: Share = ([0.059, 0.079], [0.059, 0.079]);
const BELOW: Share = ([0.033, 0.019], [0.033, 0.019]);
/// The line around a field.
const FRAME: Share = ([0.047, 0.044], [0.655, 0.645]);
/// How much of its ink is left in what is off: usually, and where more contrast is wanted, light and
/// dark.
const FADED: [f32; 3] = [0.3, 0.555, 0.5];
/// How much darker than the control the line around it is where more contrast is wanted, in the dark
/// how much lighter: each part of the colour by this, and by a share of it where the control is off.
const OUTLINE: f32 = 0.651;

/// Under something that destroys, at rest and pressed.
const HARM: [f32; 2] = [0.25, 0.35];
/// How much darker the accent is when it is pressed: usually, and where more contrast is wanted. In
/// the dark macOS makes it lighter, on which white can be read less than it has to be.
const DARKER: [f32; 2] = [0.1, 0.35];

/// How much white is in the line that is inside the edge of a menu or an alert in the dark, over the
/// light at the rim of its glass. It was measured.
const LINE_IN_THE_DARK: f32 = 0.195;

/// The edge of glass and of a window: how much white is in the line inside it, black in the one
/// outside of it and black in its shadow, light and dark, and how far down and how soft that is. It
/// was measured.
#[derive(Clone, Copy)]
struct Edge {
    rim: [f32; 2],
    line: [f32; 2],
    shadow: [f32; 2],
    down: f32,
    blur: f32,
}
const PANEL: Edge = Edge {
    rim: [0.8, 0.13],
    line: [0.0, 0.0],
    shadow: [0.094, 0.15],
    down: 6.0,
    blur: 32.0,
};
const SMALL: Edge = Edge {
    rim: [0.8, 0.29],
    line: [0.19, 0.8],
    shadow: [0.21, 0.24],
    down: 5.5,
    blur: 16.0,
};
const LARGE: Edge = Edge {
    rim: [0.6, 0.3],
    line: [0.2, 0.85],
    shadow: [0.36, 0.63],
    down: 21.0,
    blur: 42.0,
};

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
    /// How much of the ink is left where it is off, and of the line that more contrast asks for.
    pub faded: [f32; 2],
}

/// The tick in a box, the line of one that is partly on, and the arrows of a list to choose from, as
/// macOS draws them: lines through these points, in points from the corner of what they are in.
const TICK: [[f32; 2]; 3] = [[4.0, 8.75], [6.7, 11.75], [11.7, 4.85]];
const PARTLY: [[f32; 2]; 2] = [[5.75, 8.0], [10.25, 8.0]];
const MARK: f32 = 2.0;
const UP: [[f32; 2]; 3] = [[0.75, 3.5], [3.65, 0.75], [6.55, 3.5]];
const DOWN: [[f32; 2]; 3] = [[0.75, 6.65], [3.65, 9.5], [6.55, 6.65]];
const ARROW: f32 = 1.5;

/// `el` with the `line` of a field, which is around it and takes no room.
pub(crate) fn framed(el: El, line: Color) -> El {
    el.box_shadow(Shadow {
        spread: 1.0,
        color: line,
        ..Shadow::default()
    })
}

/// The sign in a box of macOS that is on, or `partly`.
pub(crate) fn tick(partly: bool, ink: Color) -> El {
    let points = if partly {
        PARTLY.to_vec()
    } else {
        TICK.to_vec()
    };
    let sign = Shape::new().stroke(points, MARK, ink);
    rune::el().size(16.0, 16.0).shape(sign)
}

/// The line of a check in a menu, and of the arrow of a line there that opens another menu.
const CHOSEN: [[f32; 2]; 3] = [[1.25, 6.5], [4.35, 10.25], [9.15, 2.75]];
const MORE: [[f32; 2]; 3] = [[0.9, 1.0], [4.6, 4.9], [0.9, 8.8]];
const SIGN: f32 = 1.5;

/// The check before a line of a menu that is on.
pub(crate) fn chosen(ink: Color) -> El {
    let sign = Shape::new().stroke(CHOSEN.to_vec(), SIGN, ink);
    rune::el().size(12.0, 12.0).shape(sign)
}

/// The arrow at the end of a line of a menu that opens another.
pub(crate) fn more(ink: Color) -> El {
    let sign = Shape::new().stroke(MORE.to_vec(), SIGN, ink);
    rune::el().size(5.5, 9.8).shape(sign)
}

/// The two arrows that say that a list opens over what they are in.
pub(crate) fn arrows(ink: Color) -> El {
    let sign = Shape::new()
        .stroke(UP.to_vec(), ARROW, ink)
        .stroke(DOWN.to_vec(), ARROW, ink);
    rune::el().size(7.3, 10.25).shape(sign)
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
            faded: self.mac_faded(),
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
        let [usual, more] = DARKER;
        let darker = if c.strong { more } else { usual };
        Ground {
            rest: c.tint,
            pressed: maia_theme::seen(to.alpha(darker), c.tint),
            off: c.tint.alpha(0.43),
            ink: c.on_tint,
            faded: [FADED[0], 0.25],
        }
    }

    /// What is left of a button that is off and has no accent: more where more contrast is wanted.
    fn mac_faded(&self) -> [f32; 2] {
        let [usual, light, dark] = FADED;
        let ink = match (self.colors.strong, self.colors.dark) {
            (false, _) => usual,
            (true, false) => light,
            (true, true) => dark,
        };
        [ink, 0.5]
    }

    /// That of something that destroys: red words on a little of their red.
    ///
    /// That of macOS lets the glass through and has words in bright red: 2.45 to 1 on light glass,
    /// 1.3 to 1 over something dark. This one looks the same on light glass and stays so over all
    /// else, and its words are as dark a red as it takes to read them.
    pub(crate) fn mac_harm(&self) -> Ground {
        let c = &self.colors;
        let [rest, pressed] = HARM;
        let over = |share| {
            let red = c.danger.alpha(share);
            if self.has_glass() {
                maia_theme::seen(red, maia_theme::usual_glass(c.dark))
            } else {
                red
            }
        };
        let (rest, pressed) = (over(rest), over(pressed));
        let on = [c.sheet, c.raised].map(|below| maia_theme::seen(pressed, below));
        let ink = c.on_own_tint(c.danger, HARM[1]);
        Ground {
            rest,
            pressed,
            off: rest.alpha(rest.a * 0.5),
            ink: maia_theme::readable(ink, &on, 4.55, c.dark),
            faded: self.mac_faded(),
        }
    }

    /// The ground of what is still to go of a bar of progress.
    pub(crate) fn mac_way(&self) -> Color {
        self.over(WAY)
    }

    /// `el` with the fine line in its lower edge that such a bar has.
    pub(crate) fn mac_sunk(&self, el: El) -> El {
        let (none, below) = (Color::TRANSPARENT, self.over(BELOW));
        el.border_linear_gradient(1.0, PI, [(0.0, none), (0.8, none), (0.88, below)])
    }

    pub(crate) fn mac_track(&self) -> Color {
        self.over(TRACK)
    }

    pub(crate) fn mac_card(&self) -> Color {
        self.over(CARD)
    }

    /// The line between two rows of a card.
    pub(crate) fn mac_parts(&self) -> Color {
        self.over(PARTS)
    }

    /// The colour of the name of a window: that of a heading, but on macOS, where it is paler.
    pub fn title_ink(&self) -> Color {
        if self.is_mac() {
            self.over(TITLED)
        } else {
            self.colors.ink
        }
    }

    /// `el` as solid as a window, with corners of `corner` points and the edge and the shadow of a
    /// window.
    pub(crate) fn window_ground(&self, el: El, corner: f32) -> El {
        let c = &self.colors;
        let corner = if self.round { corner } else { 0.0 };
        self.edged(el.fill(c.sheet).radius(corner).continuous_corners(), LARGE)
    }

    /// `el` with the line around it that light makes at an edge, a thin dark one outside of that,
    /// and its shadow. The lines take no room from what is inside.
    fn edged(&self, el: El, edge: Edge) -> El {
        let c = &self.colors;
        let of = |[light, dark]: [f32; 2]| if c.dark { dark } else { light };
        let Edge {
            rim,
            line,
            shadow,
            down,
            blur,
        } = edge;
        let around = |spread: f32, color: Color, inset: bool| Shadow {
            spread,
            color,
            inset,
            ..Shadow::default()
        };
        let el = if c.strong {
            // One line of a point, half of a pixel of it outside.
            el.box_shadow(around(0.5, c.ink.alpha(0.5), false))
                .box_shadow(around(0.5, c.ink.alpha(0.9), true))
                .box_shadow(around(1.0, c.ink.alpha(0.5), true))
        } else {
            el.box_shadow(around(0.5, Color::BLACK.alpha(of(line)), false))
                .box_shadow(around(1.0, Color::WHITE.alpha(of(rim)), true))
        };
        el.shadow(down, blur, Color::BLACK.alpha(of(shadow)))
    }

    /// `el`, which is glass, with the thin dark line around it and the shadow of `edge`.
    fn lifted_by(&self, el: El, edge: Edge) -> El {
        let of = |[light, dark]: [f32; 2]| if self.colors.dark { dark } else { light };
        let shadow = Color::BLACK.alpha(of(edge.shadow));
        // With more contrast the glass has a line of its own.
        if self.colors.strong {
            return el.shadow(edge.down, edge.blur, shadow);
        }
        let line = Shadow {
            spread: 0.5,
            color: Color::BLACK.alpha(of(edge.line)),
            ..Shadow::default()
        };
        let el = el.box_shadow(line);
        let el = if self.colors.dark {
            el.box_shadow(Shadow {
                spread: 1.0,
                color: Color::WHITE.alpha(LINE_IN_THE_DARK),
                inset: true,
                ..Shadow::default()
            })
        } else {
            el
        };
        el.shadow(edge.down, edge.blur, shadow)
    }

    /// The ground of a box, a round button and a switch that is on, and of the way a slider has come.
    pub(crate) fn mac_box(&self) -> Color {
        maia_theme::seen(self.over(BOXED), self.colors.lit)
    }

    /// The ground of the choice that is made among a few: that of a box where words can be read on
    /// it, and that of the main button elsewhere.
    pub(crate) fn mac_chosen(&self) -> Color {
        let (c, ground) = (&self.colors, self.mac_box());
        if maia_theme::contrast(c.on_tint, ground) >= 4.5 {
            ground
        } else {
            c.tint
        }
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

    /// The same for a slider, whose knob lies on its own way: nothing is seen through that.
    pub(crate) fn mac_pulled(&self) -> Color {
        let light = if self.colors.dark { 0.867 } else { 1.0 };
        maia_theme::seen(Color::WHITE.alpha(light), Color::BLACK)
    }

    /// `el`, a control, with the line around it that it has where more contrast is wanted.
    pub(crate) fn mac_outlined(&self, el: El, ground: Color) -> El {
        self.mac_outlined_as(el, ground, 1.0)
    }

    /// The colour of that line around a control on `ground`.
    fn mac_outline(&self, ground: Color, share: f32) -> Color {
        let c = &self.colors;
        let [red, green, blue, _] = maia_theme::seen(ground, c.sheet).premul_srgb(1.0);
        let by = OUTLINE * if c.dark { share } else { -share };
        let part = |part: f32| ((part + by).clamp(0.0, 1.0) * 255.0).round() as u8;
        Color::srgb_u8(part(red), part(green), part(blue))
    }

    /// The same with a `share` of that line, for what is off.
    pub(crate) fn mac_outlined_as(&self, el: El, ground: Color, share: f32) -> El {
        if self.colors.strong {
            el.border(1.0, self.mac_outline(ground, share))
        } else {
            el
        }
    }

    /// `el`, which stands on `ground`. A button of macOS does not say that the pointer is over it.
    pub(crate) fn pushes(&self, el: El, ground: Ground) -> El {
        let el = el.fill(ground.rest).press_fill(ground.pressed);
        self.mac_outlined(self.takes_keys(el), ground.rest)
    }

    /// The same look for a list that does not have the keyboard: what is selected there is quiet in
    /// the manner of macOS. In the other styles it is this one.
    #[must_use]
    pub fn resting(&self) -> Self {
        if self.is_mac() {
            self.chosen_on(maia_theme::seen(self.over(RESTING), self.colors.sheet))
        } else {
            self.clone()
        }
    }

    /// The same for what stands in the row that Return opens in a panel for finding something:
    /// Spotlight marks it quietly, as the keyboard is in the field. In the other styles it is the
    /// row of any list.
    #[must_use]
    pub fn in_found_row(&self, is_at: bool) -> Self {
        if self.is_mac() && is_at {
            let ground = maia_theme::seen(self.over(FOUND), self.colors.raised);
            self.chosen_on(ground).in_row(true)
        } else {
            self.clone()
        }
    }

    /// The same as [`Self::in_found_row`] in the manner of macOS, and as [`Self::in_row`] in the
    /// other styles, for what was made for a row that has the keyboard.
    #[must_use]
    pub fn at_found_row(&self, is_at: bool) -> Self {
        if self.is_mac() {
            self.in_found_row(is_at)
        } else {
            self.in_row(is_at)
        }
    }

    /// The same where what is chosen has this ground.
    fn chosen_on(&self, selected: Color) -> Self {
        let c = &self.colors;
        let (dark, on) = (c.dark, [selected]);
        let read = |ink| maia_theme::readable(ink, &on, 4.55, dark);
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
    /// In a program that draws no glass it is a solid ground with an edge.
    pub fn glass_ground(&self, el: El, pane: Pane, corner: f32) -> El {
        let corner = if self.round { corner } else { 0.0 };
        if !self.has_glass() {
            return self.solid_ground(el, pane, corner);
        }
        let glass = Glass::regular().radius(corner);
        let edge = match pane {
            Pane::Panel | Pane::Bar => return glass.on(el, self.around()),
            Pane::Menu => SMALL,
            Pane::Dialog => LARGE,
        };
        // What opens over the window throws the shadow of a window, and the light at the rim is
        // that of the glass.
        let el = glass.without_shadow().on(el, self.around());
        self.lifted_by(el, edge)
    }

    /// Whether glass is drawn in this program. With more contrast or less transparency it is glass
    /// too, of which macOS shows less.
    pub fn has_glass(&self) -> bool {
        self.is_mac() && maia_glass::DRAWN
    }

    /// The darkest and the lightest that glass is in this window.
    fn ends_of_glass(&self) -> [Color; 2] {
        maia_theme::ends_of_glass(&self.colors, self.glass > 0.0)
    }

    /// What glass has to know of this window.
    pub fn around(&self) -> Environment {
        Environment {
            dark: self.colors.dark,
            increase_contrast: self.colors.strong,
            reduce_transparency: self.glass <= 0.0,
            strength: self.glass,
            active: self.active,
        }
    }

    /// The same look for what stands on glass over the content: whatever is behind it, a picture of
    /// the night in a light window too, its words can be read.
    #[must_use]
    pub fn on_glass(&self) -> Self {
        if !self.has_glass() {
            return self.clone();
        }
        let c = &self.colors;
        let ends = self.ends_of_glass();
        // As pale as macOS has it or as little stronger as it takes. It lets the glass through, so
        // that it is paler where the glass is light.
        let over = if c.dark { Color::WHITE } else { Color::BLACK };
        let is_read = |ink: &Color| {
            let on = |ground| maia_theme::contrast(maia_theme::seen(*ink, ground), ground);
            ends.iter().all(|ground| on(*ground) >= 4.55)
        };
        let mut shares = (50..=100_u8).map(|share| over.alpha(f32::from(share) / 100.0));
        let quiet = shares.find(is_read).unwrap_or(over);
        let read = |ink| maia_theme::readable(ink, &ends, 4.55, c.dark);
        // With more contrast the theme has an ink of its own for it, which is stronger than that.
        let quiet = if c.strong { read(c.quiet) } else { quiet };
        // The words of a button lie on a little more than the glass.
        let buttons = ends.map(|end| maia_theme::seen(self.over(REST), end));
        let colors = maia_theme::Colors {
            ink: maia_theme::readable(c.ink, &buttons, 4.55, c.dark),
            quiet,
            accent_text: read(c.accent_text),
            danger: read(c.danger),
            warn: read(c.warn),
            good: read(c.good),
            ..*c
        };
        Self { colors, ..*self }
    }

    /// `el` on the colour that stands in for glass, with its edge and its shadow.
    pub(crate) fn solid_ground(&self, el: El, pane: Pane, corner: f32) -> El {
        let corner = if self.round { corner } else { 0.0 };
        let el = el
            .fill(self.colors.raised)
            .radius(corner)
            .continuous_corners();
        match pane {
            Pane::Panel | Pane::Bar => self.edged(el, PANEL),
            Pane::Menu => self.edged(el, SMALL),
            Pane::Dialog => self.edged(el, LARGE),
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

#[cfg(test)]
mod tests;
