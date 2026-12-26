//! The ring: the shares of the biggest things in a folder.

use std::f32::consts::TAU;

use maia_base::say;
use maia_find::space::{Key as Piece, Ring, percent};
use maia_ui::{Look, line, style};
use rune::{Color, El, Shape, Tx};

use super::{SpaceUsed, on};
use crate::app::App;
use crate::dialog::News;
use crate::panels::Id;

/// The size of the ring, how thick it is, and the gap between two slices.
pub(super) const SIDE: f32 = 208.0;
const THICK: f32 = 26.0;
const GAP: f32 = 2.0;
/// Slices that have a shade of their own.
const SHADES: u8 = 8;

/// The colour of a slice, a block and the dot of a row: one hue, the bigger the stronger.
pub(super) fn shade(look: &Look, piece: Piece) -> Color {
    let c = &look.colors;
    match piece {
        Piece::Row(row) if row < usize::from(SHADES) => {
            let step = u8::try_from(row).unwrap_or(SHADES);
            // Light adds up faster than it looks on a dark ground, where a step has to be larger.
            let less = if c.dark {
                1.0 - (1.0 - f32::from(step) * 0.075).powf(2.2)
            } else {
                f32::from(step) * 0.095
            };
            c.accent.mix(c.sheet, less)
        }
        Piece::Row(_) | Piece::Others => c.faint.mix(c.sheet, 0.5),
    }
}

/// What is `x`, `y` points from the corner of the ring; nothing in its middle and outside.
fn at(ring: &Ring, x: f32, y: f32) -> Option<Piece> {
    let (x, y) = (x - SIDE / 2.0, y - SIDE / 2.0);
    let far = x.hypot(y);
    if !(SIDE / 2.0 - THICK..=SIDE / 2.0).contains(&far) {
        return None;
    }
    // From the top on, clockwise.
    let turn = (x.atan2(-y) / TAU).rem_euclid(1.0);
    let hit =
        |slice: &&maia_find::space::Slice| turn >= slice.start && turn < slice.start + slice.share;
    ring.slices.iter().find(hit).map(|slice| slice.key)
}

impl SpaceUsed {
    /// The ring with what it is about in its middle.
    pub(super) fn ring(&self, app: &App, id: Id) -> El {
        let look = &app.look;
        let c = &look.colors;
        let ring = self.space.ring();
        let mut shape = Shape::new();
        if ring.slices.is_empty() {
            shape = shape.fill(arc(0.0, 1.0), c.field);
        }
        let gap = if ring.slices.len() > 1 {
            GAP / (SIDE / 2.0) / TAU
        } else {
            0.0
        };
        for slice in &ring.slices {
            let faint = self.pointed.is_some_and(|pointed| pointed != slice.key);
            let color = shade(look, slice.key);
            let color = if faint {
                color.mix(c.sheet, 0.55)
            } else {
                color
            };
            let end = (slice.start + slice.share - gap).max(slice.start + 0.001);
            shape = shape.fill(arc(slice.start, end), color);
        }
        let (name, size, share) = self.middle(app, &ring);
        let middle = rune::col()
            .pin(Some(THICK), Some(THICK), None, None)
            .size(SIDE - THICK * 2.0, SIDE - THICK * 2.0)
            .px(14.0)
            .center()
            .gap(1.0)
            .child(
                line(name, style::META, c.quiet)
                    .truncate_middle()
                    .max_w_full(),
            )
            .child(line(size, style::TITLE, c.ink))
            .child(line(share, style::META, c.quiet));
        rune::el()
            .key(format!("{id}/ring"))
            .size(SIDE, SIDE)
            .shape(shape)
            .child(middle)
            .on_pointer_move_local(move |app: &mut App, to, _: &mut Tx| {
                app.in_page::<Self>(id, |page, _| {
                    page.pointed = at(&page.space.ring(), to.x, to.y);
                    News::Some
                });
            })
            .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
                if !over {
                    app.in_page::<Self>(id, |page, _| {
                        page.pointed = None;
                        News::Some
                    });
                }
            })
            .role("img")
            .label("The shares of what is in the folder")
            .on_press(on(id, |page, _, tx| {
                let hit = tx.press_point();
                match hit.and_then(|to| at(&page.space.ring(), to.x, to.y)) {
                    Some(Piece::Row(row)) => page.enter(row),
                    _ => News::None,
                }
            }))
    }

    /// The words in the middle: the slice under the pointer, or the folder.
    fn middle(&self, app: &App, ring: &Ring) -> (String, String, String) {
        let share = |key| {
            let slice = ring.slices.iter().find(|slice| slice.key == key);
            slice.map(|slice| percent(slice.share)).unwrap_or_default()
        };
        match self.pointed {
            Some(Piece::Others) => (
                say::count(ring.others, "smaller item", "smaller items"),
                say::size(ring.others_size),
                share(Piece::Others),
            ),
            Some(Piece::Row(row)) => {
                let item = self.space.row(row);
                (
                    item.map(|item| item.name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    say::size(item.and_then(|item| item.size).unwrap_or(0)),
                    share(Piece::Row(row)),
                )
            }
            None => (
                app.name_of_place(self.space.folder()),
                say::size(self.space.total()),
                say::count(self.space.count(), "item", "items"),
            ),
        }
    }
}

/// The outline of a stretch of the ring from one share of it to another.
fn arc(from: f32, to: f32) -> Vec<[f32; 2]> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a circle has a hundred and eighty steps"
    )]
    let steps = (((to - from) * 180.0).ceil() as u16).max(1);
    let point = |step: u16, radius: f32| {
        let turn = (from + (to - from) * f32::from(step) / f32::from(steps)) * TAU;
        [
            SIDE / 2.0 + radius * turn.sin(),
            SIDE / 2.0 - radius * turn.cos(),
        ]
    };
    let outside = (0..=steps).map(|step| point(step, SIDE / 2.0));
    let inside = (0..=steps)
        .rev()
        .map(|step| point(step, SIDE / 2.0 - THICK));
    outside.chain(inside).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_find::space::Slice;

    #[test]
    fn a_slice_is_found_from_the_top_on_and_clockwise() {
        let slice = |key, start, share| Slice { key, start, share };
        let ring = Ring {
            slices: vec![
                slice(Piece::Row(0), 0.0, 0.5),
                slice(Piece::Row(1), 0.5, 0.25),
                slice(Piece::Others, 0.75, 0.25),
            ],
            others_size: 1,
            others: 1,
        };
        let edge = THICK / 2.0;
        let middle = SIDE / 2.0;
        assert_eq!(at(&ring, SIDE - edge, middle), Some(Piece::Row(0)));
        assert_eq!(at(&ring, middle - 5.0, SIDE - edge), Some(Piece::Row(1)));
        assert_eq!(at(&ring, middle - 5.0, edge), Some(Piece::Others));
        assert_eq!(at(&ring, middle, middle), None);
        assert_eq!(at(&ring, 0.0, 0.0), None);
    }
}
