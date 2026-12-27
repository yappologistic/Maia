//! From the colours programs ask for to those on the display.

use crate::cell::{Colour, Looks, Style};

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// The theme's colours for a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Text that asked for no colour.
    pub ink: Rgb,
    /// The background.
    pub paper: Rgb,
    /// The first sixteen: black, red, green, yellow, blue, magenta, cyan and white, then the
    /// bright ones.
    pub first: [Rgb; 16],
}

/// The colours of a piece of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    /// The text's.
    pub ink: Rgb,
    /// The background's, when it is not the terminal's own.
    pub paper: Option<Rgb>,
}

impl Palette {
    /// The colours text in `style` is drawn with.
    pub fn paint(&self, style: Style) -> Paint {
        let looks = style.looks;
        let ink = match style.ink {
            // Bold text in one of the eight colours takes its bright twin, as xterm does.
            Colour::Palette(index @ 0..8) if looks.has(Looks::BOLD) => Colour::Palette(index + 8),
            other => other,
        };
        let (mut ink, mut paper) = (
            self.colour(ink, self.ink),
            self.colour(style.paper, self.paper),
        );
        if looks.has(Looks::INVERSE) {
            (ink, paper) = (paper, ink);
        }
        if looks.has(Looks::DIM) {
            ink = mix(ink, paper);
        }
        if looks.has(Looks::HIDDEN) {
            ink = paper;
        }
        Paint {
            ink,
            paper: (paper != self.paper).then_some(paper),
        }
    }

    fn colour(&self, colour: Colour, default: Rgb) -> Rgb {
        match colour {
            Colour::Default => default,
            Colour::Rgb(red, green, blue) => [red, green, blue],
            Colour::Palette(index) => self
                .first
                .get(usize::from(index))
                .copied()
                .unwrap_or_else(|| fixed(index)),
        }
    }
}

/// Two fifths of the way from one colour to another.
fn mix(from: Rgb, to: Rgb) -> Rgb {
    let mut mixed = from;
    for (from, to) in mixed.iter_mut().zip(to) {
        *from = ((u16::from(*from) * 3 + u16::from(to) * 2) / 5) as u8;
    }
    mixed
}

/// The colours after the sixteen, which are the same in every terminal: a cube of six steps
/// each of red, green and blue, then greys.
fn fixed(index: u8) -> Rgb {
    if index >= 232 {
        return [8 + 10 * (index - 232); 3];
    }
    let index = index.saturating_sub(16);
    [index / 36, index / 6 % 6, index % 6].map(|step| if step == 0 { 0 } else { 55 + 40 * step })
}
