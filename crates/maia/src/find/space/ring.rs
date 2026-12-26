//! The ring: the shares of the biggest things in a folder.

use std::f32::consts::{FRAC_PI_2, TAU};

use maia_base::say;
use maia_find::space::{Key as Piece, Ring, Slice, percent};
use maia_ui::{Look, line, style};
use rune::{Color, Cursor, El, LineCap, Shape, Tx};

use super::{SpaceUsed, on};
use crate::app::App;
use crate::dialog::News;
use crate::panels::Id;

/// The slice that stands out reaches this much further out than the others.
const LIFT: f32 = 4.0;
/// Between two slices, the same from the inside to the outside.
const GAP: f32 = 3.0;
/// How round the corners of a slice are.
const CORNER: f32 = 4.0;

/// How large a ring is.
#[derive(Clone, Copy, Debug)]
struct Round {
    side: f32,
    inside: f32,
    outside: f32,
}

impl Round {
    fn of(side: f32) -> Self {
        let outside = side / 2.0 - LIFT;
        let thick = (outside * 0.22).round().clamp(18.0, 44.0);
        Self {
            side,
            inside: outside - thick,
            outside,
        }
    }

    /// What is `x`, `y` points from the corner of the ring; nothing in its middle and outside.
    fn at(self, ring: &Ring, x: f32, y: f32) -> Option<Piece> {
        let (x, y) = (x - self.side / 2.0, y - self.side / 2.0);
        if !(self.inside - 2.0..=self.outside + LIFT + 2.0).contains(&x.hypot(y)) {
            return None;
        }
        // From the top on, clockwise.
        let turn = (x.atan2(-y) / TAU).rem_euclid(1.0);
        ring.at(turn).map(|slice| slice.key)
    }

    /// The point `far` from the middle at `angle`, clockwise from the top.
    fn point(self, far: f32, angle: f32) -> [f32; 2] {
        let middle = self.side / 2.0;
        [middle + far * angle.sin(), middle - far * angle.cos()]
    }

    /// A ring of one piece.
    fn whole(self, color: Color) -> Shape {
        let far = f32::midpoint(self.inside, self.outside);
        let points = (0..180_u8).map(|step| self.point(far, f32::from(step) / 180.0 * TAU));
        let thick = self.outside - self.inside;
        Shape::new().stroke_with(
            points.collect::<Vec<_>>(),
            true,
            thick,
            LineCap::Butt,
            color,
        )
    }

    /// The outline of a slice. Its two straight sides are as far from those of its neighbours
    /// inside as they are outside, and its corners are round, as far as it has room for either.
    fn outline(self, slice: &Slice, lift: f32) -> Vec<[f32; 2]> {
        let (from, to) = (slice.start * TAU, (slice.start + slice.share) * TAU);
        let (inside, outside) = (self.inside, self.outside + lift);
        let room = (to - from) * inside;
        let gap = GAP.min(room * 0.4);
        let round = CORNER.min((room - gap) / 2.0);
        // The middle of a corner, and from there the turn that begins at the straight side.
        let off = |far: f32| ((gap / 2.0 + round) / far).min(1.0).asin();
        let corner = |far: f32, angle: f32, begin: f32| {
            let middle = self.point(far, angle);
            (0..=4_u8).map(move |step| {
                let turn = begin + FRAC_PI_2 * f32::from(step) / 4.0;
                [
                    middle[0] + round * turn.sin(),
                    middle[1] - round * turn.cos(),
                ]
            })
        };
        let (far, near) = (outside - round, inside + round);
        let (out, back) = (off(far), off(near));
        let arc = move |far: f32, from: f32, to: f32| {
            let steps = ((to - from).abs() * outside / 4.0).ceil().clamp(1.0, 240.0);
            (1..240_u8)
                .map(f32::from)
                .take_while(move |step| *step < steps)
                .map(move |step| self.point(far, from + (to - from) * step / steps))
        };
        corner(far, from + out, from - FRAC_PI_2)
            .chain(arc(outside, from + out, to - out))
            .chain(corner(far, to - out, to))
            .chain(corner(near, to - back, to + FRAC_PI_2))
            .chain(arc(inside, to - back, from + back))
            .chain(corner(near, from + back, from + FRAC_PI_2 * 2.0))
            .collect()
    }
}

/// The colour of a slice, of its block on the map, and of the dot in its row.
pub(super) fn shade(look: &Look, ring: &Ring, row: Option<usize>) -> Color {
    let c = &look.colors;
    let own = row.and_then(|row| ring.slice_of(row));
    let series = c.series();
    match own {
        Some((place, slice)) if slice.key != Piece::Others => series
            .get(place % series.len())
            .copied()
            .unwrap_or(c.accent),
        _ => maia_theme::between(c.sheet, c.quiet, 0.55),
    }
}

impl SpaceUsed {
    /// The slice that stands out: the one under the pointer, the one of the row there, or that of
    /// the row someone went to with the keys.
    fn lit(&self) -> Option<Piece> {
        let ring = self.space.ring();
        let slice = |row| ring.slice_of(row).map(|(_, slice)| slice.key);
        match self.pointed {
            Some(Piece::Row(row)) => slice(row),
            Some(Piece::Others) => Some(Piece::Others),
            None => slice(self.space.chosen()?),
        }
    }

    /// The ring with what it is about in its middle.
    pub(super) fn ring(&self, app: &App, id: Id, side: f32) -> El {
        let look = &app.look;
        let round = Round::of(side);
        let lit = self.lit();
        let enters = match self.pointed {
            Some(Piece::Row(row)) => self.space.row(row).is_some_and(|item| item.folder),
            _ => false,
        };
        rune::el()
            .key(format!("{id}/ring"))
            .size(side, side)
            .shape(self.slices(look, round, lit))
            .child(self.middle(app, round, lit))
            .cursor(if enters {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .on_pointer_move_local(move |app: &mut App, to, _: &mut Tx| {
                app.in_page::<Self>(id, |page, _| {
                    page.point_at(round.at(page.space.ring(), to.x, to.y))
                });
            })
            .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
                if !over {
                    app.in_page::<Self>(id, |page, _| page.point_at(None));
                }
            })
            .role("img")
            .label("The shares of what is in the folder")
            .on_press(on(id, move |page, _, tx| {
                let hit = tx.press_point();
                match hit.and_then(|to| round.at(page.space.ring(), to.x, to.y)) {
                    Some(Piece::Row(row)) => page.enter(row),
                    _ => News::None,
                }
            }))
    }

    /// The slices, of which the one that is `lit` stands out.
    fn slices(&self, look: &Look, round: Round, lit: Option<Piece>) -> Shape {
        let c = &look.colors;
        let ring = self.space.ring();
        let color = |slice: &Slice| {
            let row = match slice.key {
                Piece::Row(row) => Some(row),
                Piece::Others => None,
            };
            let color = shade(look, ring, row);
            if lit.is_some_and(|lit| lit != slice.key) {
                maia_theme::between(c.sheet, color, 0.45)
            } else {
                color
            }
        };
        match ring.slices.as_slice() {
            [] => round.whole(c.field),
            [only] => round.whole(color(only)),
            slices => slices.iter().fold(Shape::new(), |shape, slice| {
                let lift = if lit == Some(slice.key) { LIFT } else { 0.0 };
                shape.fill(round.outline(slice, lift), color(slice))
            }),
        }
    }

    /// What is written in the middle.
    fn middle(&self, app: &App, round: Round, lit: Option<Piece>) -> El {
        let c = &app.look.colors;
        let [name, size, share] = self.words(app, lit);
        let edge = round.side / 2.0 - round.inside;
        let large = (round.inside * 0.24).clamp(style::TITLE.size, 30.0);
        let large = rune::TextStyle::new(large, 600.0).lh((large * 1.3).round());
        rune::col()
            .pin(Some(edge), Some(edge), None, None)
            .size(round.inside * 2.0, round.inside * 2.0)
            .px(round.inside * 0.2)
            .center()
            .gap(2.0)
            .child(
                line(name, style::TEXT, c.quiet)
                    .truncate_middle()
                    .max_w_full(),
            )
            .child(line(size, large, c.ink))
            .child(line(share, style::META, c.quiet))
    }

    pub(super) fn point_at(&mut self, piece: Option<Piece>) -> News {
        if self.pointed == piece {
            return News::None;
        }
        self.pointed = piece;
        News::Some
    }

    /// The words in the middle: the slice that stands out, or the folder.
    fn words(&self, app: &App, lit: Option<Piece>) -> [String; 3] {
        let ring = self.space.ring();
        let share = |key| {
            let slice = ring.slices.iter().find(|slice| slice.key == key);
            slice.map(|slice| percent(slice.share)).unwrap_or_default()
        };
        match lit {
            Some(Piece::Others) => [
                say::count(ring.others, "smaller item", "smaller items"),
                say::size(ring.others_size),
                share(Piece::Others),
            ],
            Some(Piece::Row(row)) => {
                let item = self.space.row(row);
                [
                    item.map(|item| item.name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    say::size(item.and_then(|item| item.size).unwrap_or(0)),
                    share(Piece::Row(row)),
                ]
            }
            None => [
                app.name_of_place(self.space.folder()),
                say::size(self.space.total()),
                say::count(self.space.count(), "item", "items"),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(key: Piece, start: f32, share: f32) -> Slice {
        Slice { key, start, share }
    }

    #[test]
    fn a_slice_is_found_from_the_top_on_and_clockwise() {
        let ring = Ring {
            slices: vec![
                slice(Piece::Row(0), 0.0, 0.5),
                slice(Piece::Row(1), 0.5, 0.25),
                slice(Piece::Others, 0.75, 0.25),
            ],
            others_size: 1,
            others: 1,
        };
        let round = Round::of(300.0);
        let edge = LIFT + 10.0;
        let hit = |x, y| round.at(&ring, x, y);
        assert_eq!(hit(300.0 - edge, 150.0), Some(Piece::Row(0)));
        assert_eq!(hit(145.0, 300.0 - edge), Some(Piece::Row(1)));
        assert_eq!(hit(145.0, edge), Some(Piece::Others));
        assert_eq!(hit(150.0, 150.0), None);
        assert_eq!(hit(0.0, 0.0), None);
    }

    /// Slices of every size stay in their own part of the ring: none reaches into the next, and
    /// the smallest still is one.
    #[test]
    fn a_slice_keeps_to_its_own_part() {
        for side in [160.0, 236.0, 400.0] {
            let round = Round::of(side);
            for share in [0.0001, 0.004, 0.015, 0.2, 0.5, 0.9, 0.9999] {
                let part = slice(Piece::Row(0), 0.0, share);
                let outline = round.outline(&part, LIFT);
                let ring = Ring {
                    slices: vec![part],
                    ..Ring::default()
                };
                for [x, y] in &outline {
                    let far = (x - side / 2.0).hypot(y - side / 2.0);
                    assert!(x.is_finite() && y.is_finite());
                    assert!(
                        (round.inside - 0.1..=side / 2.0 + 0.1).contains(&far),
                        "{far}"
                    );
                    assert_eq!(
                        round.at(&ring, *x, *y),
                        Some(Piece::Row(0)),
                        "{side} {share}"
                    );
                }
                let next = |at: usize| outline[(at + 1) % outline.len()];
                let twice: f32 = (0..outline.len())
                    .map(|at| outline[at][0] * next(at)[1] - next(at)[0] * outline[at][1])
                    .sum();
                assert!(
                    twice > 0.0,
                    "{side} {share}: it goes round the right way once"
                );
            }
        }
    }
}
