//! How a piece of glass travels from the element it is on to the painter: as four numbers in the
//! place that Rune keeps for it, bit by bit.

use crate::glass::State;
use crate::model::{Look, LookKind};
use crate::scroll_edge::Side;

/// The places that hold glass, told from those of other painters.
pub(crate) const MARK: u32 = 0x6c_61_73;

/// What a place asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Slot {
    /// A piece of glass.
    Piece(Look),
    /// What lies over the content that goes under a bar at `side`: the colour of its ground, and
    /// whether it ends at a line.
    Edge {
        ground: [f32; 3],
        side: Side,
        hard: bool,
    },
}

const EDGE: u32 = 4;

fn bytes(color: [f32; 3]) -> u32 {
    color
        .iter()
        .fold(0, |all, c| all << 8 | u32::from(byte(*c)))
}

fn color(bits: u32) -> [f32; 3] {
    [16, 8, 0].map(|by| share((bits >> by) & 0xff))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is brought into the range first, and what is no number becomes 0"
)]
fn byte(share: f32) -> u8 {
    (share.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn share(byte: u32) -> f32 {
    f32::from(u8::try_from(byte).unwrap_or(u8::MAX)) / 255.0
}

impl Slot {
    /// As the four numbers of `El::effect_data`.
    pub(crate) fn packed(&self) -> [f32; 4] {
        let (first, second) = match *self {
            Self::Piece(look) => {
                let (kind, tint) = match look.kind {
                    LookKind::Regular => (0, 0),
                    LookKind::Clear => (1, 0),
                    LookKind::Dimmed => (2, 0),
                    LookKind::Tinted(color) => (3, bytes(color)),
                };
                let state = match look.state {
                    State::Rest => 0,
                    State::Hovered => 1,
                    State::Pressed => 2,
                };
                let flags =
                    u32::from(look.dark) | u32::from(look.active) << 1 | u32::from(look.bar) << 2;
                let strength = u32::from(byte(look.strength));
                let wishes = u32::from(look.flat) | u32::from(look.strong) << 1;
                let all = kind | state << 3 | flags << 5 | strength << 8 | wishes << 16;
                (all, tint)
            }
            Self::Edge { ground, side, hard } => {
                let foot = u32::from(side == Side::Bottom);
                (EDGE | foot << 3 | u32::from(hard) << 4, bytes(ground))
            }
        };
        [f32::from_bits(first), f32::from_bits(second), 0.0, 0.0]
    }

    /// What four numbers ask for, whatever they are.
    pub(crate) fn of([first, second, ..]: [f32; 4]) -> Self {
        let (first, second) = (first.to_bits(), second.to_bits());
        let strength = share((first >> 8) & 0xff);
        let kind = match first & 7 {
            0 => LookKind::Regular,
            1 => LookKind::Clear,
            2 => LookKind::Dimmed,
            3 => LookKind::Tinted(color(second)),
            _ => {
                return Self::Edge {
                    ground: color(second),
                    side: if first >> 3 & 1 == 1 {
                        Side::Bottom
                    } else {
                        Side::Top
                    },
                    hard: first >> 4 & 1 == 1,
                };
            }
        };
        Self::Piece(Look {
            kind,
            state: match (first >> 3) & 3 {
                0 => State::Rest,
                1 => State::Hovered,
                _ => State::Pressed,
            },
            dark: first >> 5 & 1 == 1,
            dusk: first >> 5 & 1 == 1,
            active: first >> 6 & 1 == 1,
            bar: first >> 7 & 1 == 1,
            flat: first >> 16 & 1 == 1,
            strong: first >> 17 & 1 == 1,
            strength,
        })
    }
}
