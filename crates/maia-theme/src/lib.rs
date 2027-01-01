//! Colours: the themes, and what each comes to for the parts of the window.
//!
//! A theme is twelve colours. Everything else is worked out from them here, so that every theme
//! looks like the same app, and so that text can be read in all of them.

mod accent;
mod chosen;
mod mac;
mod table;

use rune_core::Color;

pub use accent::{OF_MAC, OF_WINDOWS};
pub use mac::{closing_light, ends_of_glass, usual_glass, window_buttons};
pub use table::{Shade, THEMES, Theme};

/// The contrast text has to have, as WCAG AA asks for it.
const READABLE: f32 = 4.5;
/// The same for what is only there to be found: signs, marks, the ends of long paths.
const VISIBLE: f32 = 3.0;
/// The same for the ground of a selected row beside the others.
const STANDS_OUT: f32 = 1.2;
/// The same for the ground of selected letters in a field.
const MARKED: f32 = 1.4;
/// The same for a field on its sheet, which is only just seen.
const FIELD: f32 = 1.09;
/// How much of a window's own colour is kept at least over what the system draws behind it.
pub const LEAST_OVER_MATERIAL: f32 = 0.4;
/// The same over the desktop itself, where anything can be: white pages under a dark theme too.
pub const LEAST_OVER_DESKTOP: f32 = 0.75;
/// Colours nearer to each other than this are taken for the same.
const ALIKE: f32 = 0.07;
/// Two inks nearer to each other than this cannot be told apart, even beside each other.
const UNSEEN: f32 = 0.03;

/// The theme called `id`. An empty or unknown name is the plain light one.
pub fn by_id(id: &str) -> &'static Theme {
    // What the first versions called their light theme.
    let id = if id == "Light" { "Paper" } else { id };
    let [plain, ..] = &THEMES;
    THEMES.iter().find(|theme| theme.id == id).unwrap_or(plain)
}

/// The theme to show when the desktop is `dark` or not and `chosen` was chosen: that one, its
/// other half, or a plain one.
pub fn following(chosen: &str, dark: bool) -> &'static Theme {
    let theme = by_id(chosen);
    if theme.is_dark() == dark {
        return theme;
    }
    let mut pairs = table::PAIRS.iter();
    let half = pairs.find(|(light, night)| theme.id == if dark { *light } else { *night });
    let plain = if dark { "Night" } else { "Day" };
    by_id(half.map_or(plain, |(light, night)| if dark { night } else { light }))
}

/// What is behind a window that lets something of it through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    /// A material that the system makes light or dark as the theme is, such as Mica.
    Material,
    /// The desktop and other windows, blurred or not.
    Desktop,
    /// The ground that macOS draws in a dark window itself: nine tenths of the colour that the
    /// window has and one of the desktop picture. A light window has its own colour there.
    Tinted,
}

impl Behind {
    /// The darkest and the lightest it can be where the theme is `dark` or not.
    fn ends(self, dark: bool) -> [Color; 2] {
        let ends = match (self, dark) {
            // Windows keeps the light of its materials near one grey, whatever the wallpaper is.
            // This is wider than what is seen, since nobody promises it.
            (Self::Material, true) => [0x000000, 0x505050],
            (Self::Material, false) => [0xb0b0b0, 0xffffff],
            (Self::Desktop, _) => [0x000000, 0xffffff],
            // Measured on macOS 26 on a desktop that is black and on one that is white.
            (Self::Tinted, true) => [0x1b1b1b, 0x343434],
            (Self::Tinted, false) => [0xffffff, 0xffffff],
        };
        ends.map(Color::srgb)
    }

    /// `own`, the share of its own colour that a window keeps, as far as text stays readable.
    fn share(self, own: f32) -> f32 {
        let least = match self {
            Self::Material => LEAST_OVER_MATERIAL,
            Self::Desktop => LEAST_OVER_DESKTOP,
            // All of it is drawn by the system.
            Self::Tinted => return 0.0,
        };
        if own.is_finite() {
            own.clamp(least, 1.0)
        } else {
            1.0
        }
    }
}

impl Colors {
    /// One of two colours: the first is for light grounds, the other for dark ones.
    pub fn either(&self, [light, dark]: [u32; 2]) -> Color {
        Color::srgb(if self.dark { dark } else { light })
    }

    /// `ink` for words that stand on a ground of its own colour, of which that lets all but `share`
    /// through: moved as little as it takes to be read there, on a sheet, on a dialog and, where
    /// that can be had as well, in a chosen row.
    pub fn on_own_tint(&self, ink: Color, share: f32) -> Color {
        // A little more than has to be: the row may stand on a ground that is mixed once more.
        let least = READABLE + 0.05;
        let tinted = |ground| seen(ink.alpha(share), ground);
        let pointed_at = seen(self.hover, self.sheet);
        let usual = [self.desk, self.sheet, self.raised, pointed_at].map(tinted);
        let ink = readable(ink, &usual, least, self.dark);
        let chosen = tinted(self.selected);
        let there = readable(ink, &[chosen], least, self.dark);
        if contrast(there, chosen) >= least {
            there
        } else {
            ink
        }
    }

    /// What lies under letters that a search found, twice as strong under the ones it is at: as
    /// strong as it can be there with the letters still read.
    pub fn under_found(&self, is_current: bool) -> Color {
        let shares = (0..=55_u8).rev().map(|share| f32::from(share) / 100.0);
        let is_read =
            |share: &f32| contrast(self.ink, seen(self.warn.alpha(*share), self.sheet)) >= READABLE;
        let share = shares.into_iter().find(is_read).unwrap_or_default();
        let share = if is_current {
            share
        } else {
            (share * 0.5).min(0.24)
        };
        self.warn.alpha(share)
    }

    /// Colours for the parts of a whole that lie side by side, from the most important on: the
    /// accent, then those of code, which a theme chooses to go together. One that looks like an
    /// earlier one is left out, so there are eight at most, and two at least.
    pub fn series(&self) -> Vec<Color> {
        let code = &self.code;
        let all = [
            self.accent,
            code.string,
            code.number,
            code.keyword,
            code.function,
            code.kind,
            code.property,
            code.meta,
        ];
        let mut series: Vec<Color> = Vec::with_capacity(all.len());
        for color in all {
            if series.iter().all(|other| difference(*other, color) > ALIKE) {
                series.push(color);
            }
        }
        if series.len() < 2 {
            series.push(self.quiet);
        }
        series
    }
}

/// The colours of the seven colour labels, in the order of the labels, on light and dark grounds.
pub const LABELS: [[u32; 2]; 7] = [
    [0xd9453d, 0xf07a72],
    [0xd97a1c, 0xf2a45a],
    [0xc79a0c, 0xe8c654],
    [0x3f9a48, 0x7ccc84],
    [0x2f74d8, 0x7eb0f5],
    [0x8a55cc, 0xbd98ee],
    [0x7c8290, 0xa9afbb],
];

/// One of the two squares that lie behind what can be seen through, on light and dark grounds.
pub const CHEQUERED: [u32; 2] = [0xffffff, 0x2a2a2c];

/// The dark around a picture that is looked at: as good as black in every theme, so that nothing
/// takes from its colours.
pub fn around_pictures() -> Color {
    Color::srgb(0x0e0e0f)
}

/// The ground of the buttons that lie over such a picture.
pub fn over_pictures() -> Color {
    Color::srgb(0x1c1c1f)
}

impl Theme {
    /// Whether its ground is dark.
    pub fn is_dark(&self) -> bool {
        self.shade == Shade::Dark
    }

    /// Whether it is made for the strongest contrast.
    pub fn is_strong(&self) -> bool {
        self.strong || self.id.starts_with("HighContrast")
    }

    /// Its colours for the parts of the window.
    pub fn colors(&self) -> Colors {
        self.colors_over(None)
    }

    /// The same for a window that keeps the share `own` of its colour and lets what is `behind` it
    /// through. Only the ground of the window does; what is written there is still read, whatever
    /// is behind. The themes of the strongest contrast let nothing through but what macOS mixes
    /// into every window.
    pub fn over(&self, behind: Behind, own: f32) -> Colors {
        let is_over = !self.is_strong() || behind == Behind::Tinted;
        self.colors_over(is_over.then_some((behind, own)))
    }

    fn colors_over(&self, behind: Option<(Behind, f32)>) -> Colors {
        let [
            window,
            list,
            sidebar,
            raised,
            hover,
            selected,
            cursor,
            accent,
            ink,
            quiet,
            border,
            danger,
        ] = self.colors.map(Color::srgb);
        if self.is_of(OF_MAC) {
            return self.colors_of_mac(accent, behind);
        }
        let (dark, strong) = (self.is_dark(), self.is_strong());
        let share = |light: f32, night: f32| if dark { night } else { light };
        let desk = if strong {
            sidebar
        } else {
            below_sheet(sidebar, list, ink, dark)
        };
        let mut grounds = vec![desk, list, raised, window];
        let mut ground = desk;
        if let Some((behind, own)) = behind {
            ground = desk.alpha(behind.share(own));
            grounds.extend(behind.ends(dark).map(|end| seen(ground, end)));
        }
        let ink = readable(ink, &grounds, READABLE, dark);
        let selected = apart(selected, &[list], ink, STANDS_OUT);
        let written = |own: Color| {
            let ink = readable(own, &grounds, READABLE, dark);
            // Pages write with the same colours in the row that is chosen. Where a step nobody
            // sees is all that is missing there, it is taken.
            let there = readable(ink, &[selected], READABLE, dark);
            let is_near = difference(ink, there) <= UNSEEN;
            if is_near && contrast(there, selected) >= READABLE {
                there
            } else {
                ink
            }
        };
        let quiet = written(quiet);
        // Fields stand on lists and in dialogs, and are seen on both.
        let nearest = if contrast(list, ink) < contrast(raised, ink) {
            list
        } else {
            raised
        };
        let on_selected = on(selected, ink);
        let line = if strong {
            border
        } else {
            ink.alpha(share(0.11, 0.10))
        };
        let warn = Color::srgb(if dark { 0xe8b04a } else { 0x9a6200 });
        let good = Color::srgb(if dark { 0x6cc78a } else { 0x23783f });
        let field = apart(
            between(nearest, ink, share(0.03, 0.05)),
            &[list, raised],
            ink,
            FIELD,
        );
        Colors {
            dark,
            strong,
            desk,
            ground,
            sheet: list,
            raised,
            field,
            marked: marked(field, accent, ink),
            hover: if strong {
                hover
            } else {
                ink.alpha(share(0.05, 0.06))
            },
            press: if strong {
                hover
            } else {
                ink.alpha(share(0.09, 0.11))
            },
            stripe: ink.alpha(share(0.022, 0.026)),
            selected,
            cursor,
            on_selected,
            quiet_on_selected: {
                let mixed = on_selected.mix(selected, 0.28);
                if contrast(mixed, selected) >= READABLE {
                    mixed
                } else {
                    on_selected
                }
            },
            found_on_selected: {
                let light = on_selected.luminance() > selected.luminance();
                readable(accent, &[selected], READABLE, light)
            },
            accent: readable(accent, &grounds, VISIBLE, dark),
            tint: readable(accent, &grounds, VISIBLE, dark),
            on_tint: on(readable(accent, &grounds, VISIBLE, dark), Color::WHITE),
            lit: readable(accent, &grounds, VISIBLE, dark),
            accent_text: written(accent),
            on_accent: on(readable(accent, &grounds, VISIBLE, dark), Color::WHITE),
            ink,
            quiet,
            faint: readable(quiet.mix(list, 0.25), &[list], VISIBLE, dark),
            line,
            edge: if strong {
                border
            } else {
                ink.alpha(share(0.16, 0.18))
            },
            danger: written(danger),
            warn: written(warn),
            good: written(good),
            shade: Color::BLACK.alpha(share(0.22, 0.45)),
            shadow: Color::BLACK.alpha(if strong { 0.0 } else { share(0.14, 0.5) }),
            code: Code::from(self.code, &[list, desk], dark),
        }
    }

    /// The colours of its code when code is to look the same in all themes.
    pub fn plain_code(&self) -> Code {
        let colors = self.colors();
        let plain = by_id(if self.is_dark() { "Night" } else { "Day" });
        Code::from(plain.code, &[colors.sheet, colors.desk], self.is_dark())
    }
}

/// The colours of the parts of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// Whether the ground is dark.
    pub dark: bool,
    /// Whether the strongest contrast was asked for: lines instead of shades.
    pub strong: bool,
    /// What everything lies on: the bar at the top, the sidebar, the line at the foot.
    pub desk: Color,
    /// The same as the window itself is filled with. It lets through what is behind the window
    /// where that is wanted; otherwise it is `desk`.
    pub ground: Color,
    /// What lists and pages are written on.
    pub sheet: Color,
    /// What floats: menus, dialogs, the palette.
    pub raised: Color,
    /// The ground of a field to type in, a key cap, a chip.
    pub field: Color,
    /// Under the letters in it that are selected.
    pub marked: Color,
    /// Laid over what the pointer is at.
    pub hover: Color,
    /// Laid over what is pressed.
    pub press: Color,
    /// Laid over every other row.
    pub stripe: Color,
    /// Under what is selected.
    pub selected: Color,
    /// Around the item the keyboard is at.
    pub cursor: Color,
    /// Text on what is selected.
    pub on_selected: Color,
    /// Quiet text there.
    pub quiet_on_selected: Color,
    /// The letters there that were typed to find it.
    pub found_on_selected: Color,
    /// What is on, what the keyboard is at, how far something is.
    pub accent: Color,
    /// The same where it is a whole ground: a button, a switch that is on, how far something is. It
    /// is nearer to what was chosen than `accent`, which has to be seen as a thin line too.
    pub tint: Color,
    /// Text and signs on that.
    pub on_tint: Color,
    /// The accent as the system has it, for what holds a sign in `on_tint` and no words: ticks,
    /// switches and the ways of sliders.
    pub lit: Color,
    /// Text in the accent.
    pub accent_text: Color,
    /// Text on the accent.
    pub on_accent: Color,
    /// Text.
    pub ink: Color,
    /// Text that matters less.
    pub quiet: Color,
    /// Signs and marks that only have to be found.
    pub faint: Color,
    /// Between two regions.
    pub line: Color,
    /// Around what floats and what can be typed in.
    pub edge: Color,
    /// What destroys, and what went wrong.
    pub danger: Color,
    /// What to mind.
    pub warn: Color,
    /// What went well, and what was added.
    pub good: Color,
    /// Over the window behind a dialog.
    pub shade: Color,
    /// Under what floats.
    pub shadow: Color,
    /// Code.
    pub code: Code,
}

impl Colors {
    /// The inks of a row, which are others on the ground of one that is selected.
    pub fn inks(&self, selected: bool) -> Inks {
        if selected {
            Inks {
                name: self.on_selected,
                found: self.found_on_selected,
                more: self.quiet_on_selected,
                off: self.quiet_on_selected,
            }
        } else {
            Inks {
                name: self.ink,
                found: self.accent_text,
                more: self.quiet,
                off: self.faint,
            }
        }
    }
}

/// The colours of what is written in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inks {
    /// Its name.
    pub name: Color,
    /// The letters of the name that were typed to find it.
    pub found: Color,
    /// What else is said.
    pub more: Color,
    /// What can't be had now, and signs that only have to be found.
    pub off: Color,
}

/// The colours of code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Code {
    /// `fn`, `if`.
    pub keyword: Color,
    /// Types.
    pub kind: Color,
    /// Text.
    pub string: Color,
    /// Comments.
    pub comment: Color,
    /// Numbers and constants.
    pub number: Color,
    /// Functions.
    pub function: Color,
    /// Fields, keys, attributes of markup.
    pub property: Color,
    /// Attributes, macros, decorators.
    pub meta: Color,
}

impl Code {
    fn from(colors: [u32; 8], grounds: &[Color], dark: bool) -> Self {
        let color = |rgb| readable(Color::srgb(rgb), grounds, READABLE, dark);
        let [
            keyword,
            kind,
            string,
            comment,
            number,
            function,
            property,
            meta,
        ] = colors.map(color);
        Self {
            keyword,
            kind,
            string,
            comment,
            number,
            function,
            property,
            meta,
        }
    }
}

/// The contrast of two colours, from 1 to 21, as WCAG counts it.
pub fn contrast(one: Color, other: Color) -> f32 {
    let (one, other) = (one.luminance() + 0.05, other.luminance() + 0.05);
    one.max(other) / one.min(other)
}

/// How different two colours look: 0 for the same, 1 for black and white.
fn difference(one: Color, other: Color) -> f32 {
    let parts = one.to_oklab().into_iter().zip(other.to_oklab());
    parts
        .map(|(one, other)| (one - other).powi(2))
        .sum::<f32>()
        .sqrt()
}

/// The colour that looks `share` of the way from one colour to another. `Color::mix` counts light:
/// a small share of a light colour is a long way from a dark one to the eye.
pub fn between(from: Color, to: Color, share: f32) -> Color {
    let mut mixed = from.to_oklab();
    for (part, to) in mixed.iter_mut().zip(to.to_oklab()) {
        *part += (to - *part) * share;
    }
    Color::from_oklab_mapped(mixed)
}

/// What is seen where `over`, which lets some light through, lies on `ground`. It is mixed as the
/// screen does it, which is not by light.
pub fn seen(over: Color, ground: Color) -> Color {
    let (over_parts, under) = (over.premul_srgb(1.0), ground.premul_srgb(1.0));
    let mixed =
        |over_part: f32, under: f32| ((over_part + under * (1.0 - over.a)) * 255.0).round() as u8;
    let ([red, green, blue, _], [under_red, under_green, under_blue, _]) = (over_parts, under);
    Color::srgb_u8(
        mixed(red, under_red),
        mixed(green, under_green),
        mixed(blue, under_blue),
    )
}

/// `ink`, moved towards white or black no further than it takes to be read on all `grounds`.
pub fn readable(ink: Color, grounds: &[Color], least: f32, dark: bool) -> Color {
    let end = if dark { Color::WHITE } else { Color::BLACK };
    let enough = |ink| grounds.iter().all(|ground| contrast(ink, *ground) >= least);
    (0..=20_u8)
        .map(|step| ink.mix(end, f32::from(step) / 20.0))
        .find(|ink| enough(*ink))
        .unwrap_or(end)
}

/// `fill`, moved towards `ink` until its contrast to each of `grounds` is at `least` that.
fn apart(fill: Color, grounds: &[Color], ink: Color, least: f32) -> Color {
    let steps = (0..=16_u8).map(|step| between(fill, ink, f32::from(step) / 40.0));
    steps
        .into_iter()
        .find(|fill| {
            grounds
                .iter()
                .all(|ground| contrast(*fill, *ground) >= least)
        })
        .unwrap_or(fill)
}

/// `field` moved towards the accent until selected letters stand out in it, or as far as `ink`
/// can still be read there.
fn marked(field: Color, accent: Color, ink: Color) -> Color {
    let steps = (0..=20_u8).map(|step| between(field, accent, f32::from(step) / 40.0));
    let mut fill = field;
    for step in steps.take_while(|step| contrast(ink, *step) >= READABLE) {
        fill = step;
        if contrast(fill, field) >= MARKED {
            break;
        }
    }
    fill
}

/// What the sheet, which is `list`, lies on: `own`, or a step darker where the edge of the sheet
/// would not be seen without a line around it.
fn below_sheet(own: Color, list: Color, ink: Color, dark: bool) -> Color {
    if contrast(own, list) >= 1.05 {
        own
    } else if dark {
        own.mix(Color::BLACK, 0.3)
    } else {
        between(own, ink, 0.04)
    }
}

/// The colour of text on `fill`: `own` if it can be read there, else white, else what is read best.
fn on(fill: Color, own: Color) -> Color {
    [own, Color::WHITE]
        .into_iter()
        .find(|ink| contrast(fill, *ink) >= READABLE)
        .unwrap_or_else(|| black_or_white(fill))
}

/// Black or white, whichever is read better on `fill`.
fn black_or_white(fill: Color) -> Color {
    if contrast(fill, Color::BLACK) > contrast(fill, Color::WHITE) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_seen_and_stays_quiet_in_every_theme() {
        for theme in THEMES.iter().filter(|theme| !theme.is_strong()) {
            let c = theme.colors();
            let apart = contrast(c.field, c.sheet);
            assert!((FIELD..2.0).contains(&apart), "{} {apart}", theme.id);
            let floating = contrast(c.field, c.raised);
            assert!((FIELD..1.45).contains(&floating), "{} {floating}", theme.id);
            assert!(
                c.dark == (c.field.luminance() > c.raised.luminance()),
                "{}",
                theme.id
            );
        }
    }

    #[test]
    fn everything_written_can_be_read_in_every_theme() {
        for theme in &THEMES {
            let c = theme.colors();
            let read = |what: &str, ink: Color, ground: Color, least: f32| {
                let got = contrast(ink, ground);
                assert!(got >= least, "{}: {what} has {got:.2}", theme.id);
            };
            for ground in [c.desk, c.sheet, c.raised] {
                for (what, ink) in [
                    ("ink", c.ink),
                    ("quiet", c.quiet),
                    ("accent_text", c.accent_text),
                    ("danger", c.danger),
                    ("warn", c.warn),
                    ("good", c.good),
                ] {
                    read(what, ink, ground, READABLE);
                }
                read("accent", c.accent, ground, VISIBLE);
            }
            read("on_selected", c.on_selected, c.selected, READABLE);
            for (what, ink) in [
                ("quiet_on_selected", c.quiet_on_selected),
                ("found_on_selected", c.found_on_selected),
            ] {
                read(what, ink, c.selected, READABLE);
            }
            read("ink on what is marked", c.ink, c.marked, READABLE);
            read("what is marked", c.marked, c.field, FIELD);
            read("on_accent", c.on_accent, c.accent, READABLE);
            read("faint", c.faint, c.sheet, VISIBLE);
            for code in [c.code, theme.plain_code()] {
                read("comment", code.comment, c.sheet, READABLE);
                read("string", code.string, c.sheet, READABLE);
            }
            assert_eq!(c.sheet.luminance() < 0.2, theme.is_dark(), "{}", theme.id);
        }
    }

    #[test]
    fn words_on_a_ground_of_their_own_colour_can_be_read_in_every_theme() {
        for theme in &THEMES {
            let c = theme.colors();
            for own in [c.accent_text, c.good, c.warn, c.danger, c.quiet, c.accent] {
                for share in [0.13, 0.16, 0.28] {
                    let ink = c.on_own_tint(own, share);
                    for ground in [c.desk, c.sheet, c.raised] {
                        let got = contrast(ink, seen(own.alpha(share), ground));
                        assert!(got >= READABLE, "{}: {got:.2}", theme.id);
                    }
                }
            }
        }
    }

    #[test]
    fn what_was_found_can_be_read_and_seen_in_every_theme() {
        for theme in &THEMES {
            let c = theme.colors();
            let [here, others] = [true, false].map(|at| seen(c.under_found(at), c.sheet));
            assert!(contrast(c.ink, here) >= READABLE, "{}", theme.id);
            assert!(contrast(here, c.sheet) >= MARKED, "{}", theme.id);
            assert!(difference(here, others) > UNSEEN, "{}", theme.id);
        }
    }

    #[test]
    fn everything_on_the_ground_can_be_read_whatever_is_behind_it() {
        for theme in THEMES.iter().filter(|theme| !theme.is_strong()) {
            for (behind, own) in [
                (Behind::Material, 0.0),
                (Behind::Material, 0.6),
                (Behind::Desktop, 0.0),
                (Behind::Desktop, 0.9),
            ] {
                let c = theme.over(behind, own);
                assert!(c.ground.a < 1.0, "{}", theme.id);
                for behind in behind.ends(c.dark) {
                    let ground = seen(c.ground, behind);
                    for (what, ink, least) in [
                        ("ink", c.ink, READABLE),
                        ("quiet", c.quiet, READABLE),
                        ("accent_text", c.accent_text, READABLE),
                        ("danger", c.danger, READABLE),
                        ("warn", c.warn, READABLE),
                        ("good", c.good, READABLE),
                        ("accent", c.accent, VISIBLE),
                    ] {
                        let got = contrast(ink, ground);
                        assert!(got >= least, "{}: {what} has {got:.2}", theme.id);
                    }
                }
            }
        }
    }

    #[test]
    fn only_the_ground_lets_anything_through() {
        for theme in &THEMES {
            let (solid, over) = (theme.colors(), theme.over(Behind::Material, 0.5));
            assert_eq!(solid.ground, solid.desk, "{}", theme.id);
            assert_eq!(over.ground.a < 1.0, !theme.is_strong(), "{}", theme.id);
            for fill in [
                over.desk,
                over.sheet,
                over.raised,
                over.field,
                over.selected,
            ] {
                assert!(fill.a >= 1.0, "{}", theme.id);
            }
            // Nothing that is typed into the settings makes a window that cannot be read.
            assert!(theme.over(Behind::Desktop, f32::NAN).ground.a >= 1.0);
        }
    }

    #[test]
    fn parts_of_a_whole_can_be_told_apart_in_every_theme() {
        for theme in &THEMES {
            let c = theme.colors();
            let series = c.series();
            assert!(series.len() >= 2, "{}", theme.id);
            assert_eq!(series.first(), Some(&c.accent));
            for (at, one) in series.iter().enumerate() {
                assert!(contrast(*one, c.sheet) >= VISIBLE, "{}", theme.id);
                let others = series.iter().skip(at + 1);
                assert!(
                    others
                        .map(|other| difference(*one, *other))
                        .all(|it| it > ALIKE),
                    "{}",
                    theme.id
                );
            }
        }
    }

    #[test]
    fn a_selected_row_stands_out_in_every_theme() {
        for theme in &THEMES {
            let c = theme.colors();
            assert!(contrast(c.selected, c.sheet) >= STANDS_OUT, "{}", theme.id);
        }
    }

    #[test]
    fn names_lead_to_one_theme_each() {
        let ids: std::collections::HashSet<_> = THEMES.iter().map(|theme| theme.id).collect();
        assert_eq!(ids.len(), THEMES.len());
        assert_eq!(by_id("Light").id, "Paper");
        assert_eq!(by_id("").id, "Day");
        for (light, dark) in table::PAIRS {
            assert!(ids.contains(light) && !by_id(light).is_dark(), "{light}");
            assert!(ids.contains(dark) && by_id(dark).is_dark(), "{dark}");
        }
    }

    #[test]
    fn the_desktop_chooses_the_half_of_a_family() {
        for (chosen, dark, shown) in [
            ("Mocha", false, "Latte"),
            ("Latte", true, "Mocha"),
            ("Mocha", true, "Mocha"),
            ("Nord", false, "Day"),
            ("", true, "Night"),
            ("gone", false, "Day"),
        ] {
            assert_eq!(following(chosen, dark).id, shown);
        }
    }
}
