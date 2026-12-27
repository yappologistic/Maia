//! The same as blocks: each as large as its share.

use maia_base::names::shown;
use maia_base::say;
use maia_find::space::{Area, Key as Piece, percent};
use maia_ui::{Look, line, style};
use rune::{Color, El};

use super::ring::shade;
use super::{SpaceUsed, on};
use crate::app::App;
use crate::find::rows::nothing;
use crate::panels::Id;

const EDGE: f32 = 12.0;
/// The smallest side of what can be pressed.
const HIT: f32 = 24.0;
/// Between two blocks.
const GAP: f32 = 2.0;
/// What is thinner than this can be neither seen nor pointed at.
const THIN: f32 = 3.0;

impl SpaceUsed {
    pub(super) fn blocks(&self, app: &App, id: Id, [wide, high]: [f32; 2]) -> El {
        let look = &app.look;
        if self.space.count() == 0 {
            return nothing(look, &self.told());
        }
        let area = Area {
            x: 0.0,
            y: 0.0,
            width: (wide - EDGE * 2.0).max(0.0),
            height: (high - EDGE * 2.0).max(0.0),
        };
        let blocks = self.space.map(area);
        let own = blocks.iter().filter_map(|(piece, _)| match piece {
            Piece::Row(row) => self.space.row(*row)?.size,
            Piece::Others => None,
        });
        // What has no block of its own: how many there are, and their bytes.
        let rest = (
            (self.space.count() + 1).saturating_sub(blocks.len()),
            self.space.total().saturating_sub(own.sum()),
        );
        let blocks = blocks
            .into_iter()
            .filter(|(_, area)| area.width >= THIN && area.height >= THIN)
            .map(|(piece, area)| self.block(app, id, piece, area, rest));
        rune::el()
            .key(format!("{id}/map"))
            .role("group")
            .label("What is in the folder, each as large as its share")
            .child(
                rune::el()
                    .pin(Some(EDGE), Some(EDGE), None, None)
                    .size(area.width, area.height)
                    .children(blocks),
            )
    }

    fn block(&self, app: &App, id: Id, piece: Piece, area: Area, rest: (usize, u64)) -> El {
        let look = &app.look;
        let (name, size) = match piece {
            Piece::Row(row) => {
                let item = self.space.row(row);
                let name = item.map(|item| shown(&item.name));
                let size = item.and_then(|item| item.size).unwrap_or(0);
                (name.unwrap_or_default(), size)
            }
            Piece::Others => (format!("{} more", say::number(rest.0 as u64)), rest.1),
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "it is written as whole percents"
        )]
        let share = percent(size as f32 / self.space.total().max(1) as f32);
        let row = match piece {
            Piece::Row(row) => Some(row),
            Piece::Others => None,
        };
        let [ground, lit, ink] = colors(look, shade(look, self.space.ring(), row));
        let about = format!("{} · {share}", say::size(size));
        let (wide, high) = ((area.width - GAP).max(1.0), (area.height - GAP).max(1.0));
        // Words only where they can be read.
        let words = (wide > 56.0 && high > 26.0).then(|| {
            let both = high > 44.0;
            rune::col()
                .w_full()
                .px(8.0)
                .py(5.0)
                .child(line(name.clone(), style::LABEL, ink).truncate_middle())
                .children(both.then(|| line(about.clone(), style::META, ink).truncate()))
        });
        let here = row == Some(self.space.cursor());
        let checked = row
            .and_then(|row| self.space.row(row))
            .is_some_and(|item| self.space.is_checked(item));
        let block = rune::el()
            .key(format!("{id}/block/{}", row.unwrap_or(usize::MAX)))
            .pin(Some(area.x), Some(area.y), None, None)
            .size(wide, high)
            .radius(look.corner(style::TINY))
            .fill(ground)
            .hover_fill(lit)
            .label(format!("{name}, {about}"))
            .help(format!("{name}\n{about}"))
            .children(words);
        let block = if here || checked {
            block.border(2.0, if checked { look.colors.danger } else { ink })
        } else {
            block
        };
        // One that is too small to hit is in the list.
        match row.filter(|_| wide >= HIT && high >= HIT) {
            Some(row) => block
                .role("button")
                .on_press(on(id, move |page, _, _| page.enter(row))),
            None => block.role("img"),
        }
    }
}

/// The colours of a block that has `shade` on the ring: its own, that under the pointer, and that
/// of its words.
fn colors(look: &Look, shade: Color) -> [Color; 3] {
    let c = &look.colors;
    // Softer than on the ring, where the same colour covers less: a large block must not shout.
    // The one under the pointer comes up a step.
    let (calm, lit) = if c.dark { (0.5, 0.64) } else { (0.42, 0.56) };
    let ground = maia_theme::between(c.sheet, shade, calm);
    let ink = [c.on_accent, c.ink, c.sheet]
        .into_iter()
        .max_by(|one, other| {
            let one = maia_theme::contrast(*one, ground);
            one.total_cmp(&maia_theme::contrast(*other, ground))
        })
        .unwrap_or(c.ink);
    [ground, maia_theme::between(c.sheet, shade, lit), ink]
}
