//! Cards: rows that belong together on a ground of their own, in the manner of Windows and of macOS.

use rune::{Color, El};

use crate::look::Look;
use crate::style;

/// The corner of a card of macOS, and how far the line between two rows is from its edges.
const CARD: f32 = 12.0;
const INSET: f32 = 10.0;

/// Where a row stands on its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnCard {
    /// Nothing is above it.
    pub first: bool,
    /// Nothing is below it.
    pub last: bool,
}

impl OnCard {
    /// The place of a card that is one row.
    pub const ALONE: Self = Self {
        first: true,
        last: true,
    };
}

impl Look {
    /// `row` as a part of a card: with the ground of it, the line around it and one to the row
    /// below, which on macOS does not reach the edges. In Maia's own style there are no cards, and
    /// it stays as it is.
    ///
    /// Each row draws its part, so that a long card can be made of the rows that are in sight.
    pub fn on_card(&self, row: El, place: OnCard) -> El {
        if self.is_mac() {
            return self.on_mac_card(row, place);
        }
        if !self.is_windows() {
            return row;
        }
        let corner = |is_end: bool| {
            if is_end {
                self.corner(style::CONTROL)
            } else {
                0.0
            }
        };
        let (top, bottom) = (corner(place.first), corner(place.last));
        let above = if place.first { 1.0 } else { 0.0 };
        row.fill(self.card())
            .corners([top, top, bottom, bottom])
            .border_sides([above, 1.0, 1.0, 1.0], self.card_edge())
    }

    fn on_mac_card(&self, row: El, place: OnCard) -> El {
        let corner = |is_end: bool| if is_end { self.within(CARD, 0.0) } else { 0.0 };
        let (top, bottom) = (corner(place.first), corner(place.last));
        let below = (!place.last).then(|| {
            rune::el()
                .pin(Some(INSET), None, Some(INSET), Some(0.0))
                .h(self.hair())
                .fill(self.mac_parts())
                .inert()
                .a11y_hidden()
        });
        row.fill(self.mac_card())
            .corners([top, top, bottom, bottom])
            .continuous_corners()
            .children(below)
    }

    /// The ground of an answer that is a card of its own.
    pub fn answer_ground(&self) -> Color {
        if self.is_mac() {
            self.mac_card()
        } else {
            self.colors.field
        }
    }

    /// The ground of a card.
    pub(crate) fn card(&self) -> Color {
        let c = &self.colors;
        if c.dark { c.raised } else { c.sheet }
    }

    fn card_edge(&self) -> Color {
        let c = &self.colors;
        if c.dark {
            c.desk.mix(Color::BLACK, 0.45)
        } else {
            c.line
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Style;

    #[test]
    fn a_card_can_be_told_from_what_it_lies_on_and_read() {
        for id in [maia_theme::OF_WINDOWS.0, maia_theme::OF_WINDOWS.1] {
            let look = Look {
                style: Style::Windows,
                ..Look::new(maia_theme::by_id(id).colors())
            };
            let c = &look.colors;
            assert_ne!(look.card(), c.desk);
            assert!(
                maia_theme::contrast(look.card_edge(), look.card()) > 1.1,
                "{id}"
            );
            assert!(maia_theme::contrast(c.ink, look.card()) > 7.0, "{id}");
            assert!(maia_theme::contrast(c.quiet, look.card()) >= 4.5, "{id}");
        }
    }
}
