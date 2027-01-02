//! The shapes of the parts: Maia's own, or those in the manner of Windows 11 or of macOS.
//!
//! A part asks here for what differs, and never which system it runs on. With [`Style::Own`]
//! every answer is what Maia always had, so nothing changes where nobody asked for the other.

use std::f32::consts::PI;

use rune::{Color, El, Shadow, TextStyle};

use crate::dots::Dots;
use crate::look::Look;
use crate::mac;
use crate::style;

/// In whose manner the parts are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Maia's own.
    #[default]
    Own,
    /// That of Windows 11.
    Windows,
    /// That of macOS 26.
    Mac,
}

impl Style {
    /// How much larger everything is drawn than in Maia's own style. Text that is read is 14
    /// points high there and 13 here, and rows, buttons and signs differ by as much, so all of it
    /// grows together.
    pub const fn scale(self) -> f32 {
        match self {
            // Text that is read is 13 points high on macOS too.
            Self::Own | Self::Mac => 1.0,
            Self::Windows => SCALE,
        }
    }
}

const SCALE: f32 = 14.0 / 13.0;

/// The corners of what is pressed and typed in, and of what floats.
const SMALL: f32 = 4.0 / SCALE;
const LARGE: f32 = 8.0 / SCALE;
/// A ground with more contrast than this to what it lies on is one that calls, as the accent is.
const STANDS_OUT: f32 = 2.0;
/// The bar at what is chosen.
pub(crate) const BAR: [f32; 2] = [3.0 / SCALE, 16.0 / SCALE];

impl Look {
    /// Whether the parts are drawn in the manner of Windows 11.
    pub fn is_windows(&self) -> bool {
        self.style == Style::Windows
    }

    /// Whether the parts are drawn in the manner of macOS.
    pub fn is_mac(&self) -> bool {
        self.style == Style::Mac
    }

    /// How thick a line between two parts is. All of the window is drawn larger in the manner of
    /// Windows, and a line that grew too would be now two and now three dots thick at 200 %.
    pub fn hair(&self) -> f32 {
        1.0 / self.style.scale()
    }

    /// How wide the bar at the edge of a list is at rest and under the pointer, where this style
    /// has a say in it: a thin mark that becomes a bar when the pointer comes to it.
    pub fn scroll_bar(&self) -> Option<[f32; 2]> {
        match self.style {
            Style::Own => None,
            Style::Windows => Some([2.0 / SCALE, 6.0 / SCALE]),
            Style::Mac => Some(mac::SCROLL),
        }
    }

    /// `points` as this style has them. That of Windows knows two corners, one for what is pressed
    /// and one for what floats. What is round all over stays so.
    pub(crate) fn shaped(&self, points: f32) -> f32 {
        let is = |usual: f32| (points - usual).abs() < 0.01;
        if self.is_mac() {
            [
                (style::TINY, mac::TINY),
                (style::CONTROL, mac::CONTROL),
                (style::MENU, mac::MENU),
                (style::SHEET, mac::SHEET),
            ]
            .into_iter()
            .find_map(|(usual, there)| is(usual).then_some(there))
            .unwrap_or(points)
        } else if !self.is_windows() {
            points
        } else if is(style::MENU) || is(style::SHEET) || is(style::TAB) {
            LARGE
        } else if is(style::CONTROL) || is(style::TINY) {
            SMALL
        } else {
            points
        }
    }

    /// The ring around what the keyboard is at. That of Windows is black or white, with a bright
    /// line within: there the ground shows between the ring and what it is around.
    pub fn ring(&self) -> Color {
        if self.is_mac() {
            // A wide one that lets what is below it through, but where more contrast is wanted.
            let share = if self.colors.strong { 1.0 } else { 0.5 };
            self.colors.cursor.alpha(share)
        } else if self.is_windows() {
            self.colors.ink
        } else {
            self.colors.accent
        }
    }

    /// The heading of a dialog or a page.
    pub fn title(&self) -> TextStyle {
        if self.is_windows() {
            TextStyle::new(20.0 / SCALE, 600.0).lh(28.0 / SCALE)
        } else if self.is_mac() {
            mac::TITLE
        } else {
            style::TITLE
        }
    }

    /// What is said beside something in few words: counts, room, the heading of a part.
    pub fn caption(&self) -> TextStyle {
        if self.is_windows() {
            TextStyle {
                size: 12.0 / SCALE,
                ..style::META.lh(16.0 / SCALE)
            }
        } else if self.is_mac() {
            TextStyle {
                size: 11.0,
                ..style::META.lh(14.0)
            }
        } else {
            style::META
        }
    }

    /// What is pressed or chosen.
    pub fn label(&self) -> TextStyle {
        if self.is_windows() {
            style::TEXT
        } else if self.is_mac() {
            mac::BODY
        } else {
            style::LABEL
        }
    }

    /// Under the one of several places that is shown.
    pub fn chosen(&self) -> Color {
        if self.is_windows() {
            self.colors.hover
        } else if self.is_mac() {
            self.mac_place()
        } else {
            self.colors.press
        }
    }

    /// The bar at the left edge of a row that is chosen. Maia's own style has none.
    pub fn accent_bar(&self) -> Option<El> {
        self.is_windows().then(|| {
            rune::col()
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .justify_center()
                .inert()
                .a11y_hidden()
                .child(self.bar(BAR[1]))
        })
    }

    /// That bar alone, `long` points long.
    pub(crate) fn bar(&self, long: f32) -> El {
        let wide = BAR[0];
        let bar = rune::el().size(wide, long);
        bar.radius(self.corner(wide / 2.0)).fill(self.colors.accent)
    }

    /// What becomes of a `ground` under the pointer and while it is pressed, where this style has
    /// a say in it. A quiet one moves a little towards the ink, and steps back when it is
    /// pressed. One that stands out, as the accent does, fades towards what it lies on.
    pub(crate) fn touched(&self, ground: Color) -> Option<[Color; 2]> {
        // One that lets light through says nothing of what is seen there.
        if !self.is_windows() || ground.a < 1.0 {
            return None;
        }
        let c = &self.colors;
        let stands_out = maia_theme::contrast(ground, c.raised) > STANDS_OUT;
        let ways = match (stands_out, c.dark) {
            (true, _) => [(c.sheet, 0.09), (c.sheet, 0.17)],
            (false, true) => [(c.ink, 0.035), (c.raised, 0.5)],
            (false, false) => [(c.ink, 0.025); 2],
        };
        Some(ways.map(|(to, share)| maia_theme::between(ground, to, share)))
    }

    /// The ground of the choice that holds among several in a row. It is lifted out of the
    /// others' in the dark too.
    pub(crate) fn raised_choice(&self) -> Color {
        let c = &self.colors;
        if c.dark {
            maia_theme::between(c.raised, c.ink, 0.17)
        } else {
            c.raised
        }
    }

    /// The ground of a button that asks for nothing.
    pub(crate) fn standard(&self) -> Color {
        let c = &self.colors;
        if self.is_mac() {
            return self.mac_control().rest;
        }
        match (self.is_windows(), c.dark) {
            (false, _) => c.field,
            (true, false) => c.raised,
            (true, true) => maia_theme::between(c.raised, c.ink, 0.07),
        }
    }

    /// The line around what can be pressed or typed in, in the manner of Windows.
    fn shine(&self) -> Color {
        let c = &self.colors;
        c.ink.alpha(if c.dark { 0.015 } else { 0.08 })
    }

    /// The line around a box that is not ticked and a switch that is off, and the way of a slider that is
    /// still to go: in the manner of Windows it is as strong as it has to be to be found.
    pub(crate) fn to_be_found(&self) -> Color {
        let c = &self.colors;
        c.ink.alpha(if c.dark { 0.545 } else { 0.51 })
    }

    /// What is in such a box and such a switch: a little deeper than what they stand on.
    pub(crate) fn hollow(&self) -> Color {
        let c = &self.colors;
        if c.dark {
            Color::BLACK.alpha(0.1)
        } else {
            c.ink.alpha(0.025)
        }
    }

    /// `el`, a button or a field to press, with the line around it: a little darker below, as
    /// if light fell on it. Maia's own style has one only where the strongest contrast is wanted, for
    /// a shade alone tells little there.
    pub fn standing(&self, el: El) -> El {
        let c = &self.colors;
        if !self.is_windows() {
            return self.outlined(el);
        }
        let around = self.shine();
        if c.dark {
            // It falls on the upper edge there, and hardly more than that is seen.
            let above = c.ink.alpha(0.035);
            return el.border_linear_gradient(
                1.0,
                PI,
                [(0.0, above), (0.1, around), (1.0, around)],
            );
        }
        lit(el, around, c.ink.alpha(0.2))
    }

    /// `el` with a line around it where the strongest contrast is wanted, and as it is elsewhere.
    pub fn outlined(&self, el: El) -> El {
        if self.is_mac() {
            return self.mac_outlined(el, self.colors.sheet);
        }
        if self.colors.strong {
            el.border(1.0, self.colors.line)
        } else {
            el
        }
    }

    /// The same for one in the accent or another strong colour.
    pub(crate) fn standing_strong(&self, el: El) -> El {
        if !self.is_windows() {
            return el;
        }
        let below = if self.colors.dark { 0.14 } else { 0.4 };
        lit(el, Color::WHITE.alpha(0.08), Color::BLACK.alpha(below))
    }

    /// The colour of the line around a panel and the tab that stands on it: that of a line on the
    /// panel. The line itself lets light through, and would be one colour beside the panel, where
    /// the window shines through, and another one at the tab.
    pub fn edge(&self) -> Color {
        maia_theme::seen(self.colors.line, self.colors.sheet)
    }

    /// The soft line around a panel of the window, given by its left and top, its width and its
    /// height: it lies on the ground as a layer. A tab can lie over the line, since it is an
    /// element of its own. It touches the panel at every scale of the screen, whose `dots` these
    /// are. Maia's own style has it for the strongest contrast alone.
    pub fn layer_edge(&self, rect: [f32; 4], dots: Dots) -> Option<El> {
        (self.is_windows() || self.colors.strong).then(|| {
            let [left, top, wide, high] = around(rect, dots);
            self.moves(rune::el())
                .pin(Some(left), Some(top), None, None)
                .size(wide, high)
                .radius(self.corner(style::SHEET) + dots.points(dots.line()))
                .border(1.0, self.edge())
                .inert()
                .a11y_hidden()
        })
    }

    /// The dark line and the shadow around what floats in the manner of Windows, where `corner` tells how high
    /// it does: a dialog, a menu, or something small such as a tooltip. They are as they were measured
    /// there. The line lies beside the thing and not on it.
    pub(crate) fn lifted(&self, corner: f32) -> Vec<Shadow> {
        let dark = self.colors.dark;
        let shade = |y: f32, blur: f32, [light, night]: [f32; 2]| Shadow {
            y: self.seen(y),
            blur: self.seen(blur),
            color: Color::BLACK.alpha(if dark { night } else { light }),
            ..Shadow::default()
        };
        let line = Shadow {
            spread: self.seen(1.0),
            ..shade(0.0, 0.0, [0.06, 0.2])
        };
        if corner >= style::SHEET {
            let [near, far] = [
                shade(2.0, 14.0, [0.15, 0.37]),
                shade(32.0, 43.0, [0.19, 0.37]),
            ];
            vec![line, near, far]
        } else if corner > style::CONTROL {
            vec![line, shade(8.0, 11.0, [0.14, 0.26])]
        } else {
            vec![line, shade(4.0, 5.5, [0.14, 0.26])]
        }
    }

    /// `field`, a frame to type in. While the element `input` in it has the keyboard, it has a
    /// ring or, in the manner of Windows, a line in the accent below.
    pub(crate) fn typing(&self, field: El, input: &str, wrong: bool, ground: Color) -> El {
        let c = &self.colors;
        let own = |usual: Color| if wrong { c.danger } else { usual };
        let field = field.radius(self.corner(style::CONTROL));
        if self.is_mac() {
            let ring = if wrong {
                c.danger.alpha(self.ring().a)
            } else {
                self.ring()
            };
            let field = field.fill(ground).focus_within_ring(3.0, 0.0, ring);
            // One that has a ground can be seen without a line.
            return if ground == self.field_ground() || c.strong || wrong {
                mac::framed(field, own(self.mac_frame()))
            } else {
                field
            };
        }
        if !self.is_windows() {
            return field
                .fill(ground)
                .border(1.0, own(c.line))
                .focus_within_ring(2.0, -1.0, own(c.accent));
        }
        let below = own(self.field_foot());
        // A ring that is wide enough fills the line. It lies on the one that is there else, so
        // it is not cut off where the border begins. Its ends stop where the corners turn up.
        let corner = self.corner(style::CONTROL);
        let end = corner * 0.5;
        let line = rune::el()
            .pin(Some(end), None, Some(end), Some(0.0))
            .h(self.seen(2.0))
            .focus_ring_for(input, 1.0, -1.0, own(c.accent))
            .focus_ring_always()
            .focus_ring_radius(0.0)
            .inert()
            .a11y_hidden();
        lit(field.fill(ground), own(self.shine()), below).child(line)
    }

    /// The ground of a field, for what is in one and has a ground of its own under the pointer.
    pub fn field_ground(&self) -> Color {
        if self.is_mac() {
            return self.colors.sheet;
        }
        self.standard()
    }

    /// The ground of a field in the bar at the top or in the sidebar. The window itself is below
    /// it there: what shines through that shines through the field, which would else be a hole.
    pub fn field_on_window(&self) -> Color {
        let c = &self.colors;
        if self.is_mac() {
            return self.mac_control().rest;
        }
        match (c.ground.a < 1.0 && self.is_windows(), c.dark) {
            (false, _) => self.standard(),
            (true, true) => c.ink.alpha(0.07),
            (true, false) => c.raised.alpha(0.6),
        }
    }

    /// `el` in the box of a field with this `ground`, for what is pressed and not typed in there:
    /// it stands beside fields and looks like them.
    pub fn like_field(&self, el: El, ground: Color) -> El {
        let c = &self.colors;
        let el = el.radius(self.corner(style::CONTROL)).fill(ground);
        if self.is_mac() {
            mac::framed(el, self.mac_frame())
        } else if self.is_windows() {
            lit(el, self.shine(), self.field_foot())
        } else {
            el.border(1.0, c.line)
        }
    }

    /// The line below a field that nobody types in.
    fn field_foot(&self) -> Color {
        let c = &self.colors;
        c.ink.alpha(if c.dark { 0.52 } else { 0.5 })
    }
}

/// `el` with a line `around` it that is `below` at its lower edge.
fn lit(el: El, around: Color, below: Color) -> El {
    el.border_linear_gradient(1.0, PI, [(0.0, around), (0.9, around), (1.0, below)])
}

/// The left, top, width and height of a line that touches what is at `[x, y, w, h]` from outside.
fn around([x, y, w, h]: [f32; 4], dots: Dots) -> [f32; 4] {
    let line = dots.line();
    let [left, top] = [x, y].map(|from| dots.at(from) - line);
    let [right, foot] = [x + w, y + h].map(|to| dots.at(to) + line);
    [left, top, right - left, foot - top].map(|it| dots.points(it))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks() -> [Look; 2] {
        [Style::Own, Style::Windows].map(|style| Look {
            style,
            ..Look::new(maia_theme::by_id("Day").colors())
        })
    }

    #[test]
    fn what_is_touched_changes_a_little_and_can_still_be_read() {
        for id in [maia_theme::OF_WINDOWS.0, maia_theme::OF_WINDOWS.1] {
            for accent in [
                [1.0, 0.95, 0.0],
                [0.0; 3],
                [1.0; 3],
                [0.47; 3],
                [0.0, 0.47, 0.83],
            ] {
                let theme = maia_theme::by_id(id).with_accent(Some(accent));
                let mut look = Look::new(theme.colors());
                assert_eq!(look.touched(look.colors.accent), None);
                look.style = Style::Windows;
                let c = look.colors;
                let grounds = [
                    (look.standard(), c.ink),
                    (look.raised_choice(), c.ink),
                    (c.accent, c.on_accent),
                ];
                for (ground, ink) in grounds {
                    let states = look.touched(ground).expect("this style has a say");
                    for state in states {
                        let ([light, ..], [was, ..]) = (state.to_oklab(), ground.to_oklab());
                        let moved = (light - was).abs();
                        assert!((0.01..0.17).contains(&moved), "{id} {accent:?} {moved}");
                        let read = maia_theme::contrast(ink, state);
                        assert!(read >= 3.5, "{id} {accent:?} {read}");
                    }
                }
            }
        }
    }

    /// What is seen of controls on the machines they were measured on: the ground they stand on, a button at
    /// rest, under the pointer and held, and the line of a box that is not ticked.
    const MEASURED: [(&str, [u32; 5]); 2] = [
        (
            maia_theme::OF_WINDOWS.0,
            [0xf9f9f9, 0xfdfdfd, 0xf9f9f9, 0xf9f9f9, 0x898989],
        ),
        (
            maia_theme::OF_WINDOWS.1,
            [0x272727, 0x343434, 0x3a3a3a, 0x2e2e2e, 0x9c9c9c],
        ),
    ];

    /// The cards that they stand on here are not quite as light, so it is the steps from there that count.
    #[test]
    fn controls_stand_out_as_much_as_those_of_windows() {
        for (id, [page, theirs @ ..]) in MEASURED {
            let look = Look {
                style: Style::Windows,
                ..Look::new(maia_theme::by_id(id).colors())
            };
            let c = &look.colors;
            let card = if c.dark { c.raised } else { c.sheet };
            let [over, held] = look.touched(look.standard()).expect("it has a say");
            let line = maia_theme::seen(look.to_be_found(), card);
            let light = |color: Color| color.premul_srgb(1.0)[0] * 255.0;
            let ours = [look.standard(), over, held, line].map(|it| light(it) - light(card));
            for (at, (ours, theirs)) in ours.into_iter().zip(theirs).enumerate() {
                let theirs = (theirs & 0xff) as f32 - (page & 0xff) as f32;
                assert!(
                    (ours - theirs).abs() <= 4.0,
                    "{id}, {at}: {ours} and not {theirs}"
                );
            }
        }
    }

    /// What floats higher has a larger shadow, and every one has its line beside it and not on it.
    #[test]
    fn what_floats_higher_has_more_of_a_shadow() {
        let [_, windows] = looks();
        let all = [style::CONTROL, style::MENU, style::SHEET].map(|it| windows.lifted(it));
        for shadows in &all {
            let [line, ..] = shadows[..] else {
                panic!("there is a line")
            };
            assert!((line.spread * windows.style.scale() - 1.0).abs() < 1e-5);
            assert_eq!((line.y, line.blur), (0.0, 0.0));
        }
        let deep = all.map(|shadows| shadows.iter().map(|it| it.y).fold(0.0, f32::max));
        assert!(deep.is_sorted_by(|low, high| low < high), "{deep:?}");
    }

    #[test]
    fn lines_are_one_point_thick_as_they_are_seen() {
        for look in looks() {
            assert!((look.hair() * look.style.scale() - 1.0).abs() < 1e-6);
        }
        let [own, windows] = looks();
        assert_eq!((own.hair(), own.scroll_bar()), (1.0, None));
        assert!(windows.scroll_bar().is_some_and(|[rest, held]| rest < held));
    }

    #[test]
    fn corners_are_four_and_eight_points_as_they_are_seen() {
        let [own, windows] = looks();
        let seen = |look: &Look, points| look.corner(points) * look.style.scale();
        for (points, there) in [
            (style::TINY, 4.0),
            (style::CONTROL, 4.0),
            (style::TAB, 8.0),
            (style::MENU, 8.0),
            (style::SHEET, 8.0),
        ] {
            assert_eq!(own.corner(points), points);
            assert!((seen(&windows, points) - there).abs() < 0.01, "{points}");
        }
        // Half of a height is a pill in both.
        assert_eq!(windows.corner(10.0), 10.0);
        let straight = Look {
            round: false,
            ..windows
        };
        assert_eq!(straight.corner(style::MENU), 0.0);
    }

    #[test]
    fn maias_own_style_asks_for_nothing_new() {
        let [own, windows] = looks();
        let c = &own.colors;
        assert_eq!(own.style, Style::default());
        assert_eq!(own.style.scale(), 1.0);
        assert_eq!((own.ring(), own.chosen()), (c.accent, c.press));
        assert_eq!(own.standard(), c.field);
        assert_eq!((own.title(), own.label()), (style::TITLE, style::LABEL));
        assert!(own.accent_bar().is_none() && windows.accent_bar().is_some());
        assert_eq!(windows.ring(), c.ink);
    }

    #[test]
    fn the_line_around_a_panel_touches_it_at_every_scale_of_the_screen() {
        for density in [
            1.0, 1.0769, 1.25, 1.346, 1.5, 1.615, 1.75, 1.885, 2.0, 2.154, 3.0,
        ] {
            let dots = Dots::new(density);
            for from in [42.0, 208.0, 243.5, 311.3] {
                let [left, top, wide, high] = around([from, from, 400.0, 300.0], dots);
                // Where Rune draws the edges, and the inside of a line as thick as it draws it.
                let [first, last] = [left, left + wide].map(|it| dots.at(it));
                assert_eq!(first + dots.line(), dots.at(from), "{density} {from}");
                assert_eq!(
                    last - dots.line(),
                    dots.at(from + 400.0),
                    "{density} {from}"
                );
                let [first, last] = [top, top + high].map(|it| dots.at(it));
                assert_eq!(first + dots.line(), dots.at(from), "{density} {from}");
                assert_eq!(
                    last - dots.line(),
                    dots.at(from + 300.0),
                    "{density} {from}"
                );
            }
        }
    }

    #[test]
    fn a_field_on_the_window_lets_through_what_the_window_does() {
        for id in [maia_theme::OF_WINDOWS.0, maia_theme::OF_WINDOWS.1] {
            let theme = maia_theme::by_id(id);
            let field = |style: Style, colors: maia_theme::Colors| {
                let look = Look {
                    style,
                    ..Look::new(colors)
                };
                look.field_on_window()
            };
            let clear = || theme.over(maia_theme::Behind::Material, 0.0);
            assert!(field(Style::Windows, theme.colors()).a > 0.99, "{id}");
            assert!(field(Style::Windows, clear()).a < 0.99, "{id}");
            // Maia's own style has the ground there that its fields have everywhere.
            assert_eq!(field(Style::default(), clear()), clear().field, "{id}");
        }
    }
}
