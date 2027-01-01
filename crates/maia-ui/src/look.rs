//! What a view has to know to draw itself.

use maia_theme::Colors;
pub use maia_theme::Inks;
use rune::{Color, El, HelpLook, Shadow, TextStyle};

use crate::mac::{self, Pane};
use crate::shape::Style;
use crate::show::cap;
use crate::style;
use crate::sys::TOGETHER;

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
    /// Whether what opens, closes and changes place glides; never while nothing moves.
    pub smooth: bool,
    /// Whether pointing at something says what it is.
    pub tooltips: bool,
    /// Buttons with a ground of their own at rest.
    pub grounded: bool,
    /// How strong the glass is in the manner of macOS, from 0, where nothing is seen through it, to 1.
    pub glass: f32,
    /// Whether the window is the one being worked in. Only the manner of macOS draws the others in
    /// another way.
    pub active: bool,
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
            smooth: false,
            tooltips: true,
            grounded: false,
            glass: 0.0,
            active: true,
            room: 1.0,
        }
    }

    /// The same for what stands in a row, where `is_chosen` says that it has the ground of what is
    /// selected. Other colours are needed there where that is a loud one: with the strongest
    /// contrast, and in the manner of macOS.
    #[must_use]
    pub fn in_row(&self, is_chosen: bool) -> Self {
        let colors = if is_chosen && (self.colors.strong || self.is_mac()) {
            self.colors.on_chosen()
        } else {
            self.colors
        };
        Self { colors, ..*self }
    }

    /// The same for what stands in the row that a list is at, where `has_keys` says whether the list
    /// has the keyboard. In the manner of macOS that row has a ground of its own also without it.
    #[must_use]
    pub fn at_row(&self, is_at: bool, has_keys: bool) -> Self {
        if self.is_mac() {
            self.in_mac_row(is_at, has_keys)
        } else {
            self.in_row(is_at && has_keys)
        }
    }

    /// The same as [`Self::at_row`] in the manner of macOS, and this one in the other styles, for
    /// what was made for the quiet grounds that those have.
    #[must_use]
    pub fn in_mac_row(&self, is_at: bool, has_keys: bool) -> Self {
        match (self.is_mac() && is_at, has_keys) {
            (false, _) => self.clone(),
            (true, true) => self.in_row(true),
            (true, false) => self.resting().in_row(true),
        }
    }

    /// The quiet ink for words on `ground`, which is not one that the whole window has: in the
    /// manner of macOS the nearest that can be read there.
    pub fn quiet_on(&self, ground: Color) -> Color {
        self.read_on(self.colors.quiet, ground)
    }

    /// `ink` for words on `ground`, in the same way.
    pub fn read_on(&self, ink: Color, ground: Color) -> Color {
        let c = &self.colors;
        if !self.is_mac() {
            return ink;
        }
        let grounds = [c.sheet, c.raised].map(|below| maia_theme::seen(ground, below));
        maia_theme::readable(ink, &grounds, 4.55, c.dark)
    }

    /// The ground of a badge that has `share` of `ink` in it, and what can be read on that. On the
    /// loud ground that macOS has under what is chosen it has less of it where it takes that.
    pub fn own_tint(&self, ink: Color, share: f32) -> (Color, Color) {
        let c = &self.colors;
        let usual = (ink.alpha(share), c.on_own_tint(ink, share));
        if !self.is_mac() {
            return usual;
        }
        let is_read = |(ground, ink): &(Color, Color)| {
            maia_theme::contrast(*ink, maia_theme::seen(*ground, c.sheet)) >= 4.5
        };
        let none = (ink.alpha(0.0), c.ink);
        let less = [1.0, 0.75, 0.5, 0.25, 0.0].map(|part| share * part);
        let mut less = less
            .map(|share| (ink.alpha(share), c.on_own_tint(ink, share)))
            .into_iter();
        less.find(is_read).unwrap_or(none)
    }

    /// `ink` for a sign on a ground of which it is `share`: in the manner of macOS the nearest that
    /// can be read there.
    pub fn on_own(&self, ink: Color, share: f32) -> Color {
        if self.is_mac() {
            self.colors.on_own_tint(ink, share)
        } else {
            ink
        }
    }

    /// `points`, or what the style has in their place, where corners are round, else none.
    pub fn corner(&self, points: f32) -> f32 {
        if self.round { self.shaped(points) } else { 0.0 }
    }

    /// The height of a row with one line of text.
    pub fn row(&self) -> f32 {
        if self.is_windows() {
            // The usual there, as it is seen.
            return self.seen((32.0 * self.room).round().max(22.0));
        }
        if self.is_mac() {
            // As Finder has them.
            return (20.0 * self.room).round().max(18.0);
        }
        (28.0 * self.room).round().max(20.0)
    }

    /// What is drawn as `points` when all of the window is as large as its style has it: sizes
    /// that somebody else has written down.
    pub fn seen(&self, points: f32) -> f32 {
        points / self.style.scale()
    }

    /// [`Look::accent_bar`] at what is chosen in a part that does not have the keyboard.
    pub fn quiet_bar(&self) -> Option<El> {
        let colors = Colors {
            accent: self.colors.faint,
            ..self.colors
        };
        Self { colors, ..*self }.accent_bar()
    }

    /// The heading of a page that fills a window or a large sheet.
    pub fn page_title(&self) -> TextStyle {
        if self.is_windows() {
            TextStyle::new(self.seen(28.0), 600.0).lh(self.seen(36.0))
        } else if self.is_mac() {
            mac::PAGE
        } else {
            self.title()
        }
    }

    /// What lies over the window while something is open in front of it.
    pub(crate) fn smoke(&self) -> Color {
        if self.is_windows() {
            Color::BLACK.alpha(0.3)
        } else {
            self.colors.shade
        }
    }

    /// `el` as something that floats over the window: its ground, its edge and its shadow.
    pub fn float(&self, el: El, corner: f32) -> El {
        let c = &self.colors;
        if self.is_mac() {
            let corner = self.corner(corner);
            let pane = if corner > mac::MENU {
                Pane::Dialog
            } else {
                Pane::Menu
            };
            return self.solid_ground(el, pane, corner);
        }
        let el = el.fill(c.raised).radius(self.corner(corner));
        if self.is_windows() {
            return self.lifted(el.border(1.0, c.line));
        }
        el.border(1.0, c.edge)
            .shadow(2.0, 6.0, c.shadow.alpha(0.5))
            .shadow(12.0, 36.0, c.shadow)
    }

    /// The same for a menu, an alert or a note: where there is glass it stands on that.
    pub fn floats(&self, el: El, corner: f32) -> El {
        if !self.is_mac() {
            return self.float(el, corner);
        }
        let corner = self.corner(corner);
        let pane = if corner > mac::MENU {
            Pane::Dialog
        } else {
            Pane::Menu
        };
        self.glass_ground(el, pane, corner)
    }

    /// `el` as something that can be pressed: what lies under it when the pointer is at it, when
    /// it is pressed and when the keyboard is.
    pub fn answers(&self, el: El, ground: Option<Color>) -> El {
        let c = &self.colors;
        let on = |over: Color| {
            ground.map_or(over, |ground| {
                if ground.a < 1.0 && self.is_mac() {
                    stacked(over, ground)
                } else {
                    laid(over, ground)
                }
            })
        };
        let el = match ground {
            Some(ground) => el.fill(ground),
            None => el,
        };
        let [hover, press] = ground
            .and_then(|ground| self.touched(ground))
            .unwrap_or_else(|| [on(c.hover), on(c.press)]);
        self.takes_keys(el.hover_fill(hover).press_fill(press))
    }

    /// `row`, a [`check`](crate::check) and what it is for, as one thing to press. On macOS nothing
    /// lies under it while the pointer is at it, and the ring of the keyboard is around the box.
    pub fn ticked(&self, row: El) -> El {
        if self.is_mac() {
            self.takes_keys(row).no_focus_ring()
        } else {
            self.answers(row, None)
        }
    }

    /// The ring of the keyboard in the manner of macOS on `part`, which is what is seen of a control
    /// that is larger than it looks. That one has none of its own then.
    pub(crate) fn ringed(&self, part: El) -> El {
        part.focus_ring(3.0, 0.0, self.ring())
    }

    /// `el` as something that the keyboard can be at and press.
    pub(crate) fn takes_keys(&self, el: El) -> El {
        // That of macOS lies close to what it is around.
        let [wide, apart] = if self.is_mac() {
            [3.0, 0.0]
        } else {
            [2.0, 1.0]
        };
        el.focus_ring(wide, apart, self.ring())
            .focusable(true)
            .press_on_return()
    }

    /// Text that says more about `el` once the pointer rests on it, when that is wanted.
    pub fn helped(&self, el: El, more: impl Into<String>) -> El {
        self.helped_with(el, more, &[])
    }

    /// The same with the keys that do it, as this system writes them.
    pub(crate) fn helped_with(&self, el: El, more: impl Into<String>, keys: &[String]) -> El {
        if !self.tooltips {
            return el;
        }
        if self.is_windows() || self.is_mac() {
            return el.help(with_keys(more.into(), keys));
        }
        el.help(more).help_keys(keys.iter().map(|key| cap(key)))
    }

    /// How tooltips look, where the style has a say in it: a small card like the others that float,
    /// with corners as small as those of a button.
    pub fn help_look(&self) -> Option<HelpLook> {
        if self.is_mac() {
            return Some(self.mac_help());
        }
        self.is_windows().then(|| {
            let c = &self.colors;
            HelpLook::system(c.dark)
                .fill(c.raised)
                .ink(c.ink)
                .ring(self.hair(), c.line)
                .radius(self.corner(style::CONTROL))
                .padding(self.seen(8.0), self.seen(6.0))
                .font(style::META)
                .max_width(Some(self.seen(320.0)))
                .shadows([Shadow {
                    y: 4.0,
                    blur: 8.0,
                    color: c.shadow,
                    ..Shadow::default()
                }])
        })
    }

    /// A tooltip of macOS: a plain slip with small letters.
    fn mac_help(&self) -> HelpLook {
        let c = &self.colors;
        let (letters, [ground, ink, line, edge, shade]) = if c.dark {
            (Color::WHITE, [0.047, 0.9, 0.137, 0.5, 0.1])
        } else {
            (Color::BLACK, [0.147, 0.7, 0.1, 0.13, 0.17])
        };
        let ground = maia_theme::seen(c.ink.alpha(ground), c.sheet);
        let (ink, ring) = if c.strong {
            (c.ink, (1.0, c.ink.alpha(0.7)))
        } else {
            // The light falls on its edge, in the dark and in a light window.
            let line = maia_theme::seen(Color::WHITE.alpha(line), ground);
            (maia_theme::seen(letters.alpha(ink), ground), (0.5, line))
        };
        HelpLook::system(c.dark)
            .fill(ground)
            .ink(ink)
            .ring(ring.0, ring.1)
            .radius(self.corner(1.0))
            .padding(6.0, 2.0)
            .font(self.caption())
            .max_width(Some(320.0))
            .shadows([
                Shadow {
                    spread: 0.5,
                    color: Color::BLACK.alpha(edge),
                    ..Shadow::default()
                },
                Shadow {
                    y: 2.0,
                    blur: 8.0,
                    color: Color::BLACK.alpha(shade),
                    ..Shadow::default()
                },
            ])
    }

    /// Text that says what `el` is once the pointer rests on it, and to a screen reader always.
    pub fn told(&self, el: El, what: &str, keys: &[String]) -> El {
        self.helped_with(el.label(what), what, keys)
    }
}

/// `words` and the keys for the same in brackets, as Windows and macOS say them in a tooltip.
fn with_keys(words: String, keys: &[String]) -> String {
    if keys.is_empty() {
        return words;
    }
    let keys: Vec<&str> = keys.iter().map(|key| cap(key)).collect();
    format!("{words} ({})", keys.join(TOGETHER))
}

/// `over`, which may let light through, on `ground`.
pub(crate) fn laid(over: Color, ground: Color) -> Color {
    ground.mix(over.alpha(1.0), over.a)
}

/// `over` on `ground`, both of which let light through.
fn stacked(over: Color, ground: Color) -> Color {
    let share = 1.0 - (1.0 - over.a) * (1.0 - ground.a);
    let part = over.a / share.max(f32::EPSILON);
    ground.alpha(1.0).mix(over.alpha(1.0), part).alpha(share)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(style: Style) -> Look {
        Look {
            style,
            ..Look::new(maia_theme::by_id("Day").colors())
        }
    }

    #[test]
    fn rows_are_as_high_as_the_style_has_them_and_follow_the_room_that_was_chosen() {
        let (mut own, mut windows) = (look(Style::Own), look(Style::Windows));
        let seen = |look: &Look| look.row() * look.style.scale();
        assert_eq!(own.row(), 28.0);
        assert!((seen(&windows) - 32.0).abs() < 1e-3);
        for room in [0.7, 0.8, 1.25, 1.6] {
            (own.room, windows.room) = (room, room);
            // Whole points, so that rows below each other are all as high.
            assert!((seen(&windows).round() - seen(&windows)).abs() < 1e-3);
            assert_eq!(own.row() < 28.0, seen(&windows) < 32.0, "{room}");
        }
    }

    #[test]
    fn a_tooltip_of_windows_says_its_keys_in_words_on_a_card_of_the_theme() {
        let (own, windows) = (look(Style::Own), look(Style::Windows));
        let keys = ["Ctrl", "C"].map(str::to_owned);
        let both = [cap("Ctrl"), cap("C")].join(TOGETHER);
        assert_eq!(with_keys("Copy".into(), &keys), format!("Copy ({both})"));
        assert_eq!(with_keys("Copy".into(), &[]), "Copy");
        assert_eq!(own.help_look(), None);
        let card = windows.help_look().map(|help| (help.ink, help.radius));
        assert_eq!(
            card,
            Some((windows.colors.ink, windows.corner(style::CONTROL)))
        );
    }

    #[test]
    fn what_was_written_down_as_seen_is_seen_so() {
        for style in [Style::Own, Style::Windows] {
            let look = look(style);
            assert!((look.seen(20.0) * style.scale() - 20.0).abs() < 1e-4);
        }
    }
}
