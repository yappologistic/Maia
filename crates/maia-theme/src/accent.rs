//! The pairs of themes that go with Windows 11 and with macOS. They are written down like every
//! other, but their accent is the one that somebody chose for the whole desktop, whatever that is.

use rune_core::Color;

use crate::table::Theme;

/// The light one and the dark one, by their names in the settings.
pub const OF_WINDOWS: (&str, &str) = ("WindowsLight", "WindowsDark");
/// The same for macOS.
pub const OF_MAC: (&str, &str) = ("MacLight", "MacDark");

/// How far the accent of Windows is moved towards the ink of a theme, as a share of the way from black to
/// white: a dark window has a lighter one, and a light window one that is a little darker.
const LIGHTER: f32 = 0.24;
const DARKER: f32 = 0.06;

/// None of Windows is made lighter than this: yellow would end as white. One that is brighter stays.
const BRIGHT: f32 = 0.82;

impl Theme {
    /// Whether it is one of those that take the accent of the desktop.
    pub fn takes_accent(&self) -> bool {
        self.is_of(OF_WINDOWS) || self.is_of(OF_MAC)
    }

    /// Whether it is one of this `pair`.
    pub fn is_of(&self, pair: (&str, &str)) -> bool {
        self.id == pair.0 || self.id == pair.1
    }

    /// The same theme in the accent of the desktop, each part of it from 0 to 1. A theme that has
    /// colours of its own stays as it is, and so does one where nothing sensible is said.
    ///
    /// Any colour may come in: what is worked out from the theme can still be read, since that
    /// moves the accent as far as it takes.
    #[must_use]
    pub fn with_accent(&self, accent: Option<[f32; 3]>) -> Self {
        let mut theme = self.clone();
        let accent = accent.filter(|parts| parts.iter().all(|part| part.is_finite()));
        let Some(accent) = accent.filter(|_| self.takes_accent()) else {
            return theme;
        };
        let [red, green, blue] = accent.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut accent = Color::srgb_u8(red, green, blue);
        // macOS says it as it is to be seen, one for light grounds and one for dark ones.
        if self.is_of(OF_WINDOWS) {
            let mut parts = accent.to_oklab();
            let [light, ..] = &mut parts;
            *light = if self.is_dark() {
                (*light + LIGHTER).min(light.max(BRIGHT))
            } else {
                (*light - DARKER).max(0.0)
            };
            accent = Color::from_oklab_mapped(parts);
        }
        let [_, _, _, _, _, _, _, own, ..] = &mut theme.colors;
        *own = written(accent);
        theme
    }
}

/// `color` as the table writes it.
fn written(color: Color) -> u32 {
    let [red, green, blue, _] = color.premul_srgb(1.0);
    [red, green, blue].into_iter().fold(0, |all, part| {
        all << 8 | u32::from((part.clamp(0.0, 1.0) * 255.0).round() as u8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Behind, READABLE, STANDS_OUT, THEMES, VISIBLE, by_id, contrast};

    /// Some that Windows offers, and some that are hard to write on.
    const HARD: [(&str, [f32; 3]); 15] = [
        ("yellow", [1.0, 0.95, 0.0]),
        ("white", [1.0, 1.0, 1.0]),
        ("black", [0.0, 0.0, 0.0]),
        ("grey", [0.47, 0.47, 0.47]),
        ("lime", [0.0, 1.0, 0.0]),
        ("red", [1.0, 0.0, 0.0]),
        ("navy", [0.0, 0.0, 0.5]),
        ("the usual", [0.0, 0.47, 0.83]),
        ("gold", [1.0, 0.73, 0.0]),
        ("orange", [0.85, 0.23, 0.0]),
        ("brick", [0.91, 0.07, 0.14]),
        ("green", [0.06, 0.49, 0.06]),
        ("violet", [0.36, 0.18, 0.57]),
        ("orchid", [0.89, 0.0, 0.55]),
        ("teal", [0.0, 0.72, 0.76]),
    ];

    fn pair() -> [&'static Theme; 2] {
        [by_id(OF_WINDOWS.0), by_id(OF_WINDOWS.1)]
    }

    #[test]
    fn everything_can_be_read_in_any_accent() {
        for theme in pair() {
            for (name, accent) in HARD {
                let theme = theme.with_accent(Some(accent));
                let solid = theme.colors();
                for c in [solid, theme.over(Behind::Material, 0.0)] {
                    let read = |what: &str, ink: Color, ground: Color, least: f32| {
                        let got = contrast(ink, ground);
                        assert!(got >= least, "{} {name}: {what} has {got:.2}", theme.id);
                    };
                    for ground in [c.desk, c.sheet, c.raised] {
                        read("accent", c.accent, ground, VISIBLE);
                        read("accent_text", c.accent_text, ground, READABLE);
                    }
                    read("on_accent", c.on_accent, c.accent, READABLE);
                    read("on_selected", c.on_selected, c.selected, READABLE);
                    read("quiet", c.quiet_on_selected, c.selected, READABLE);
                    read("found", c.found_on_selected, c.selected, READABLE);
                    read("marked", c.ink, c.marked, READABLE);
                    read("selected", c.selected, c.sheet, STANDS_OUT);
                    read("bar on selected", c.accent, c.selected, 2.0);
                }
            }
        }
    }

    /// Without lines to help: what lies on what is seen by its ground alone.
    #[test]
    fn the_layers_can_be_told_apart() {
        for theme in pair() {
            let c = theme.colors();
            for (what, one, other) in [
                ("the list on the window", c.sheet, c.desk),
                ("a dialog on its buttons", c.raised, c.desk),
            ] {
                let got = contrast(one, other);
                assert!(got >= 1.1, "{}: {what} has {got:.3}", theme.id);
            }
        }
    }

    #[test]
    fn the_accent_is_the_one_that_was_chosen() {
        for theme in pair() {
            let of = |accent| theme.with_accent(accent).colors();
            let green = of(Some([0.06, 0.49, 0.06])).accent;
            assert!(green.g > green.r && green.g > green.b, "{}", theme.id);
            assert_ne!(green, of(None).accent);
            // The usual blue is much like what Windows makes of it for a light and a dark window.
            let blue = of(Some([0.0, 0.47, 0.83])).accent;
            assert!(crate::difference(blue, of(None).accent) < 0.06);
        }
    }

    #[test]
    fn a_bright_accent_keeps_its_colour() {
        for theme in pair() {
            for bright in [[1.0, 0.95, 0.0], [1.0, 0.73, 0.0]] {
                let made = theme.with_accent(Some(bright)).colors().accent;
                assert!(made.g > made.b * 2.0, "{} {made:?}", theme.id);
            }
        }
    }

    #[test]
    fn no_other_theme_is_touched_and_no_nonsense_taken() {
        let red = Some([1.0, 0.0, 0.0]);
        for theme in &THEMES {
            let same = theme.with_accent(red).colors == theme.colors;
            assert_eq!(same, !theme.takes_accent(), "{}", theme.id);
            assert_eq!(theme.with_accent(None).colors, theme.colors);
            let nonsense = Some([f32::NAN, 0.0, 0.0]);
            assert_eq!(theme.with_accent(nonsense).colors, theme.colors);
        }
    }

    #[test]
    fn the_two_are_halves_of_one() {
        let taking = THEMES.iter().filter(|theme| theme.takes_accent());
        assert_eq!(taking.count(), 4);
        assert_eq!(crate::following(OF_WINDOWS.0, true).id, OF_WINDOWS.1);
        assert_eq!(crate::following(OF_WINDOWS.1, false).id, OF_WINDOWS.0);
    }
}
