//! The colours of macOS 26, for the pair of themes that goes with it.
//!
//! macOS says most of its colours as black or white that lets much through. What text is written in
//! is worked out here as it is seen on its ground; what lies under text stays as macOS has it,
//! since it lies on more than one ground. All numbers are what a real one gives and draws. Where
//! something could not be read with them, it is moved as little as it takes.

use rune_core::Color;

use crate::{
    Behind, Code, Colors, FIELD, READABLE, Theme, VISIBLE, apart, black_or_white, contrast,
    readable, seen,
};

/// Text on a loud ground is white wherever that can be read as well as this: the ground is made
/// darker then until it reads as it should. Where it cannot, as on yellow, the text is dark.
const NEARLY: f32 = 3.0;

/// The contrast that is worked out for text: a screen rounds colours, and it is to be as readable then.
const DRAWN: f32 = READABLE + 0.05;

/// How much of the accent lies under a line that is written in it.
const OWN: f32 = 0.07;

/// One of the colours of the system as it has it on light and on dark grounds, and on both once more
/// where more contrast is wanted.
struct Tone([u32; 4]);

const RED: Tone = Tone([0xff383c, 0xff4245, 0xe9152d, 0xff6165]);
const ORANGE: Tone = Tone([0xff8d28, 0xff9230, 0xc55300, 0xffa056]);
const GREEN: Tone = Tone([0x34c759, 0x30d158, 0x008932, 0x4ad968]);

/// The darkest and the lightest that large glass of macOS is, over black and over white.
const GLASS_ENDS: [[u32; 2]; 2] = [[0xaeaeae, 0xfafaf9], [0x0f0f0f, 0x5d5d5d]];
/// The same where less transparency is wanted. macOS has one grey there, f2f2f2 or 141414, with a
/// little of the colours behind it: green and blue make it as bright or as dark as this.
const FLAT_ENDS: [[u32; 2]; 2] = [[0xeeeeee, 0xf8f8f8], [0x0b0b0b, 0x212121]];
/// And where more contrast is wanted, with what strong colours behind it do.
const STRONG_ENDS: [[u32; 2]; 2] = [[0xdddddd, 0xfafafa], [0x0a0a0a, 0x565656]];

/// Between which two colours glass is in a window with these colours, whatever is behind it. It is
/// `clear` unless less transparency is wanted.
pub fn ends_of_glass(colors: &Colors, clear: bool) -> [Color; 2] {
    let [light, night] = match (clear, colors.strong) {
        (false, _) => FLAT_ENDS,
        (true, true) => STRONG_ENDS,
        (true, false) => GLASS_ENDS,
    };
    (if colors.dark { night } else { light }).map(Color::srgb)
}

/// Large glass over the window itself, light or `dark`: what it mostly is.
pub fn usual_glass(dark: bool) -> Color {
    Color::srgb(if dark { 0x1a1a1a } else { 0xfafaf9 })
}

/// The grounds: the window with its lists and pages, and glass that lets nothing through, which is
/// under the sidebar, menus and dialogs.
const WINDOW: Tone = Tone([0xffffff, 0x1e1e1e, 0xffffff, 0x202020]);
const GLASS: Tone = Tone([0xf2f2f2, 0x141414, 0xfefefe, 0x151515]);

/// The eight accents of the system on light and on dark grounds, and what it takes instead of them
/// where more contrast is wanted.
const STRONGER: [([u32; 2], [u32; 2]); 8] = [
    ([0x989898, 0x8c8c8c], [0x6b6b6b, 0x757575]),
    ([0xe0383e, 0xff5257], [0xc4262b, 0xdd363c]),
    ([0xf7821b, 0xf7821b], [0xbd5600, 0xb75e10]),
    ([0xffc726, 0xffc600], [0x9c6b00, 0x9b6d05]),
    ([0x62ba46, 0x62ba46], [0x3a8524, 0x3a8524]),
    ([0x007aff, 0x007aff], [0x0040dd, 0x1774da]),
    ([0x953d96, 0xa550a7], [0x953d96, 0xc131c3]),
    ([0xf74f9e, 0xf74f9e], [0xcf307a, 0xd4317d]),
];

/// The three buttons of a window of macOS, for pictures of one that is drawn elsewhere.
pub fn window_buttons() -> [Color; 3] {
    [0xff5f57, 0xfebc2e, 0x28c840].map(Color::srgb)
}

/// How much black or white is in each of these, in the same order.
type Shares = [f32; 4];

const TEXT: Shares = [0.847, 0.847, 1.0, 1.0];
const QUIET: Shares = [0.498, 0.549, 0.757, 0.698];
const FAINT: Shares = [0.259, 0.247, 0.557, 0.498];
const LINE: Shares = [0.098, 0.098, 0.349, 0.298];
/// Under every other row.
const STRIPE: Shares = [0.043, 0.047, 0.078, 0.098];
/// Under a button on glass while the pointer is at it, and while it is pressed.
const HOVER: Shares = [0.054, 0.085, 0.15, 0.15];
const PRESS: Shares = [0.103, 0.149, 0.35, 0.3];
/// Under a control.
const CONTROL: Shares = [0.075, 0.078, 0.173, 0.175];

impl Tone {
    fn at(&self, place: usize) -> Color {
        Color::srgb(self.0.get(place).copied().unwrap_or_default())
    }
}

/// The accent of the system in all it is used for there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Accent {
    /// Itself.
    plain: Color,
    /// Under what is selected.
    selected: Color,
    /// Around what the keyboard is at.
    ring: Color,
    /// Under selected letters.
    marked: Color,
}

impl Accent {
    /// What macOS makes of `plain`. These lines go through what it gives for each of its eight
    /// accents, with no part more than two of 255 beside.
    fn of(plain: Color, dark: bool) -> Self {
        let made = |times, more| moved(plain, times, more);
        if dark {
            Self {
                plain,
                selected: made(0.9035, -21.4),
                ring: made(1.18, 25.5),
                marked: made(0.298, 63.0),
            }
        } else {
            Self {
                plain,
                selected: made(0.943, -15.5),
                ring: made(1.06, -26.4),
                marked: made(0.3, 178.5),
            }
        }
    }

    /// The same where more contrast is wanted: there what is selected is in the accent itself, and
    /// the ring lets nothing through.
    fn stronger(plain: Color, dark: bool) -> Self {
        let known = STRONGER.iter().find_map(|(usual, more)| {
            let place = usize::from(dark);
            let is = |tone: &u32| Color::srgb(*tone) == plain;
            more.get(place).filter(|_| usual.get(place).is_some_and(is))
        });
        let plain = known.map_or_else(|| under_white(plain), |known| Color::srgb(*known));
        let of = Self::of(plain, dark);
        let ring = if dark {
            moved(plain, 0.9, 50.0)
        } else {
            moved(plain, 0.9, -23.0)
        };
        Self {
            selected: plain,
            ring,
            ..of
        }
    }
}

/// Each part of `color` this many times, and so much of 255 more.
fn moved(color: Color, times: f32, more: f32) -> Color {
    let [red, green, blue, _] = color.premul_srgb(1.0);
    let part = |part: f32| (part * 255.0 * times + more).clamp(0.0, 255.0).round() as u8;
    Color::srgb_u8(part(red), part(green), part(blue))
}

/// The button that closes a window, where its window is in front.
const CLOSES: Tone = Tone([0xff5c5f, 0xff5c5f, 0xe9152d, 0xff6165]);

/// The colour of the button that closes a window of macOS, in a window with these `colors`.
pub fn closing_light(colors: &Colors) -> Color {
    CLOSES.at(usize::from(colors.dark) + 2 * usize::from(colors.strong))
}

/// `ground` as little darker as it takes for white text on it.
fn under_white(ground: Color) -> Color {
    // A step is less than anybody sees.
    let mut darker = (0..=80_u8).map(|step| ground.mix(Color::BLACK, f32::from(step) / 100.0));
    let dark = darker.find(|ground| contrast(*ground, Color::WHITE) >= DRAWN);
    dark.unwrap_or(Color::BLACK)
}

/// `ground` as it has to be for text on it, and the colour of that text.
fn written_on(ground: Color) -> (Color, Color) {
    if contrast(ground, Color::WHITE) < NEARLY {
        (ground, black_or_white(ground))
    } else {
        (under_white(ground), Color::WHITE)
    }
}

/// The same for what also has to be seen on `grounds`, as a line or a sign in the accent has to.
fn written_and_seen(plain: Color, grounds: &[Color], dark: bool) -> (Color, Color) {
    let is_seen = |it: Color| grounds.iter().all(|on| contrast(it, *on) >= VISIBLE);
    let it = readable(plain, grounds, VISIBLE, dark);
    let white = under_white(it);
    if contrast(plain, Color::WHITE) >= NEARLY && is_seen(white) {
        (white, Color::WHITE)
    } else {
        (it, black_or_white(it))
    }
}

/// `ground`, moved away from `ink` until that can be read on it.
fn on_ink(ground: Color, ink: Color) -> Color {
    let end = black_or_white(ink);
    let mut steps = (0..=50_u8).map(|step| ground.mix(end, f32::from(step) / 50.0));
    let ground = steps.find(|ground| contrast(ink, *ground) >= DRAWN);
    ground.unwrap_or(end)
}

impl Theme {
    /// The same theme with the contrast that macOS has where more of it is wanted. Only those of
    /// macOS have one.
    #[must_use]
    pub fn stronger(&self) -> Self {
        Self {
            strong: self.is_of(crate::OF_MAC),
            ..self.clone()
        }
    }

    /// The colours of this theme, which is one of the two of macOS, in the `accent` that it has.
    pub(crate) fn colors_of_mac(&self, accent: Color, behind: Option<(Behind, f32)>) -> Colors {
        let (dark, strong) = (self.is_dark(), self.is_strong());
        let place = usize::from(dark) + 2 * usize::from(strong);
        let share = |shares: Shares| shares.get(place).copied().unwrap_or_default();
        let over = if dark { Color::WHITE } else { Color::BLACK };
        let (window, glass) = (WINDOW.at(place), GLASS.at(place));

        let mut grounds = vec![window, glass];
        let mut lists = vec![window];
        let mut ground = window;
        if let Some((behind, own)) = behind {
            ground = window.alpha(behind.share(own));
            let ends = behind.ends(dark).map(|end| seen(ground, end));
            grounds.extend(ends);
            if behind == Behind::Tinted && dark {
                // The lists of a window stand on it too, with every other row lighter.
                let stripe = over.alpha(share(STRIPE));
                lists.extend(ends.into_iter().chain(ends.map(|end| seen(stripe, end))));
                grounds.extend(&lists);
            }
        }
        let written = |ink| readable(ink, &grounds, DRAWN, dark);
        let as_seen = |shares| seen(over.alpha(share(shares)), window);

        let made = if strong {
            Accent::stronger(accent, dark)
        } else {
            Accent::of(accent, dark)
        };
        let (tint, on_tint) = written_on(made.plain);
        let (loud, on_loud) = written_and_seen(made.plain, &grounds, dark);
        let (selected, on_selected) = written_on(made.selected);
        let ink = written(as_seen(TEXT));
        // Words in the accent also stand on a little of it, as the heading of a change does.
        let mut with_tint = grounds.clone();
        with_tint.push(seen(loud.alpha(OWN), window));
        Colors {
            dark,
            strong,
            desk: window,
            ground,
            sheet: window,
            raised: glass,
            field: apart(as_seen(CONTROL), &[window, glass], ink, FIELD),
            marked: on_ink(made.marked, ink),
            hover: over.alpha(share(HOVER)),
            press: over.alpha(share(PRESS)),
            stripe: over.alpha(share(STRIPE)),
            selected,
            cursor: readable(made.ring, &lists, VISIBLE, dark),
            on_selected,
            quiet_on_selected: on_selected,
            found_on_selected: on_selected,
            accent: loud,
            tint,
            on_tint,
            lit: made.plain,
            accent_text: readable(made.plain, &with_tint, DRAWN, dark),
            on_accent: on_loud,
            ink,
            quiet: written(as_seen(QUIET)),
            faint: readable(as_seen(FAINT), &grounds, VISIBLE, dark),
            line: over.alpha(share(LINE)),
            edge: over.alpha(share(LINE)),
            danger: written(RED.at(place)),
            warn: written(ORANGE.at(place)),
            good: written(GREEN.at(place)),
            shade: Color::BLACK.alpha(0.2),
            shadow: Color::BLACK.alpha(if dark { 0.5 } else { 0.25 }),
            code: Code::from(self.code, &grounds, dark),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OF_MAC, by_id};

    /// An accent of macOS, and what macOS makes of it for what is selected, for the ring of the
    /// keyboard and for selected letters: measured on macOS 26.
    type Row = [[i32; 3]; 4];

    #[rustfmt::skip]
    const ON_LIGHT: [Row; 7] = [
        [[224, 56, 62], [196, 38, 43], [211, 33, 39], [246, 196, 197]],
        [[247, 130, 27], [217, 107, 10], [236, 112, 2], [253, 218, 187]],
        [[255, 199, 38], [225, 172, 21], [244, 185, 14], [255, 238, 190]],
        [[98, 186, 70], [77, 160, 51], [78, 171, 48], [208, 234, 200]],
        [[0, 122, 255], [0, 100, 225], [0, 103, 244], [179, 215, 255]],
        [[149, 61, 150], [125, 42, 126], [132, 38, 133], [223, 197, 224]],
        [[247, 79, 158], [217, 59, 134], [236, 57, 141], [253, 203, 226]],
    ];
    #[rustfmt::skip]
    const ON_DARK: [Row; 7] = [
        [[255, 82, 87], [209, 53, 57], [255, 122, 128], [139, 87, 89]],
        [[247, 130, 27], [201, 96, 3], [255, 179, 58], [137, 102, 71]],
        [[255, 198, 0], [209, 158, 0], [255, 255, 26], [139, 122, 63]],
        [[98, 186, 70], [67, 147, 42], [141, 245, 108], [92, 118, 84]],
        [[0, 122, 255], [0, 89, 209], [26, 169, 255], [63, 99, 139]],
        [[165, 80, 167], [128, 52, 130], [220, 120, 222], [112, 87, 113]],
        [[247, 79, 158], [201, 51, 121], [255, 119, 212], [137, 87, 110]],
    ];

    fn parts(color: Color) -> [i32; 3] {
        let [red, green, blue, _] = color.premul_srgb(1.0);
        [red, green, blue].map(|part| (part * 255.0).round() as i32)
    }

    fn near(one: [i32; 3], other: [i32; 3], far: i32) -> bool {
        one.iter()
            .zip(other)
            .all(|(one, other)| (one - other).abs() <= far)
    }

    /// Accents of every kind: the eight of the system, and as many made up as it takes to meet the
    /// hard ones.
    fn accents() -> impl Iterator<Item = [f32; 3]> {
        let known = ON_LIGHT
            .into_iter()
            .chain(ON_DARK)
            .map(|[accent, ..]| accent);
        let grey = [[152; 3], [140; 3], [0; 3], [255; 3], [118; 3]];
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as i32 & 0xff
        };
        let made_up = std::iter::repeat_with(move || [next(), next(), next()]).take(400);
        let all = known.chain(grey).chain(made_up);
        all.map(|accent| accent.map(|part| part as f32 / 255.0))
    }

    /// The colours for every accent, light and dark, with the usual contrast and with more.
    fn every() -> impl Iterator<Item = (String, Colors)> {
        accents().flat_map(|accent| {
            [OF_MAC.0, OF_MAC.1].into_iter().flat_map(move |id| {
                let theme = by_id(id).with_accent(Some(accent));
                [theme.clone(), theme.stronger()].map(|theme| {
                    let name = format!("{id} {accent:?} strong {}", theme.is_strong());
                    (name, theme.colors())
                })
            })
        })
    }

    #[test]
    fn each_accent_becomes_what_macos_makes_of_it() {
        for (rows, dark) in [(ON_LIGHT, false), (ON_DARK, true)] {
            for [accent, selected, ring, marked] in rows {
                let [red, green, blue] = accent.map(|part| part as u8);
                let made = Accent::of(Color::srgb_u8(red, green, blue), dark);
                for (what, made, real) in [
                    ("selected", made.selected, selected),
                    ("ring", made.ring, ring),
                    ("marked", made.marked, marked),
                ] {
                    let made = parts(made);
                    assert!(near(made, real, 2), "{accent:?} {what}: {made:?} {real:?}");
                }
            }
        }
    }

    #[test]
    fn with_more_contrast_the_accent_is_the_one_macos_has_for_it() {
        for (accent, ring, marked, dark) in [
            ([224, 56, 62], [153, 11, 15], [237, 190, 192], false),
            ([247, 130, 27], [146, 54, 0], [235, 205, 179], false),
            ([255, 199, 38], [117, 73, 0], [225, 211, 179], false),
            ([0, 122, 255], [0, 34, 175], [179, 198, 245], false),
            ([247, 79, 158], [163, 20, 86], [241, 193, 215], false),
            ([255, 82, 87], [248, 98, 103], [129, 79, 81], true),
            ([98, 186, 70], [101, 169, 82], [80, 103, 74], true),
            ([0, 122, 255], [70, 154, 245], [70, 98, 128], true),
        ] {
            let [red, green, blue] = accent.map(|part| part as u8);
            let made = Accent::stronger(Color::srgb_u8(red, green, blue), dark);
            assert!(
                near(parts(made.ring), ring, 2),
                "{accent:?} {:?}",
                parts(made.ring)
            );
            assert!(
                near(parts(made.marked), marked, 2),
                "{accent:?} {:?}",
                parts(made.marked)
            );
            assert_eq!(made.selected, made.plain);
        }
        // One that the system has made stronger itself is left as it is.
        let given = Color::srgb(0x0040dd);
        assert_eq!(Accent::stronger(given, false).plain, given);
    }

    #[test]
    fn everything_written_can_be_read_in_any_accent_and_with_more_contrast() {
        for (name, c) in every() {
            let read = |what: &str, ink: Color, ground: Color, least: f32| {
                let got = contrast(ink, ground);
                assert!(got >= least, "{name}: {what} has {got:.2}");
            };
            read("on_accent", c.on_accent, c.accent, READABLE);
            read("on_tint", c.on_tint, c.tint, READABLE);
            read("a tick", c.on_tint, c.lit, VISIBLE);
            for ink in [c.on_selected, c.quiet_on_selected, c.found_on_selected] {
                read("what is selected", ink, c.selected, READABLE);
            }
            read("selected letters", c.ink, c.marked, READABLE);
            let own = seen(c.accent.alpha(OWN), c.sheet);
            read("the accent on a little of it", c.accent_text, own, READABLE);
            read("what the keyboard is at", c.cursor, c.sheet, VISIBLE);
            for ground in [c.ground, c.desk, c.sheet, c.raised] {
                for ink in [c.ink, c.quiet, c.accent_text, c.danger, c.warn, c.good] {
                    read("text", ink, ground, READABLE);
                }
                read("faint", c.faint, ground, VISIBLE);
                for over in [c.hover, c.press, c.stripe] {
                    read(
                        "ink on what is touched",
                        c.ink,
                        seen(over, ground),
                        READABLE,
                    );
                }
                read("quiet on a stripe", c.quiet, seen(c.stripe, ground), 4.0);
            }
        }
    }

    #[test]
    fn what_stands_on_the_ground_that_macos_tints_can_be_read_on_every_desktop() {
        for accent in accents() {
            for id in [OF_MAC.0, OF_MAC.1] {
                let theme = by_id(id).with_accent(Some(accent));
                for theme in [theme.clone(), theme.stronger()] {
                    let c = theme.over(Behind::Tinted, 1.0);
                    let name = format!("{id} {accent:?} strong {}", theme.is_strong());
                    for end in Behind::Tinted.ends(c.dark) {
                        let ground = seen(c.ground, end);
                        assert!(near(parts(ground), parts(end), 0), "{name}: {ground:?}");
                        let stripe = c.dark.then(|| seen(c.stripe, ground));
                        for on in std::iter::once(ground).chain(stripe) {
                            for (what, ink, least) in [
                                ("ink", c.ink, READABLE),
                                ("quiet", c.quiet, READABLE),
                                ("the accent", c.accent_text, READABLE),
                                ("danger", c.danger, READABLE),
                                ("warn", c.warn, READABLE),
                                ("good", c.good, READABLE),
                                ("faint", c.faint, VISIBLE),
                                ("the keyboard", c.cursor, VISIBLE),
                            ] {
                                let got = contrast(ink, on);
                                assert!(got >= least, "{name}: {what} has {got:.2}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn colours_of_the_system_are_kept_where_they_can_be_read() {
        for (id, selected, accent) in [
            (OF_MAC.0, 0x0064e1, 0x007aff),
            (OF_MAC.1, 0x0059d1, 0x007aff),
        ] {
            let c = by_id(id).colors();
            assert!(near(parts(c.selected), parts(Color::srgb(selected)), 1));
            assert_eq!(c.on_tint, Color::WHITE);
            // White is a little too weak on that blue: it is moved, but not so that anybody sees.
            let tint = parts(c.tint);
            assert!(near(tint, parts(Color::srgb(accent)), 18), "{tint:?}");
        }
    }

    #[test]
    fn more_contrast_is_more_everywhere() {
        for id in [OF_MAC.0, OF_MAC.1] {
            let (usual, more) = (by_id(id).colors(), by_id(id).stronger().colors());
            assert!(more.strong && !usual.strong);
            let on = |c: &Colors, ink: Color| contrast(seen(ink, c.sheet), c.sheet);
            for (what, one, other) in [
                ("ink", on(&usual, usual.ink), on(&more, more.ink)),
                ("quiet", on(&usual, usual.quiet), on(&more, more.quiet)),
                ("line", on(&usual, usual.line), on(&more, more.line)),
                ("stripe", on(&usual, usual.stripe), on(&more, more.stripe)),
            ] {
                assert!(other > one, "{id} {what}: {one:.2} {other:.2}");
            }
        }
        for id in ["Day", "HighContrastDark"] {
            assert_eq!(by_id(id).stronger().colors(), by_id(id).colors(), "{id}");
        }
    }
}
