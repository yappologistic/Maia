//! The conflicts of a file: both sides of each, and which to keep.

use maia_git::act::{Conflict, Side};
use maia_ui::{Button, Look, line, style};
use rune::{Color, El, ScrollSpec, Tx};

use super::Changes;
use super::deeds::Deed;
use crate::app::App;
use crate::git::diff::{HIGH, note, shifted};
use crate::git::page::changes_of;
use crate::panels::Id;

/// Lines shown of a side. Who has more to compare opens the file.
const MOST: usize = 200;

/// The colours of the two sides, on light and on dark.
const OURS: [u32; 2] = [0x001f_7ae0, 0x006b_b1ff];
const THEIRS: [u32; 2] = [0x0093_35a8, 0x00d0_87e0];

impl Changes {
    pub(super) fn conflicts(&self, app: &App, id: Id, all: &[Conflict], room: [f32; 2]) -> El {
        // Git calls the side that was there "HEAD"; a person knows it by its branch.
        let status = app.tab_of(id).and_then(|tab| tab.status());
        let branch = status.map_or("HEAD", |status| status.branch()).to_owned();
        let rows = rune::col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                all.len(),
                160.0,
                |_: &App, at| at.to_string().into(),
                move |app: &App, at| {
                    let changes = changes_of(app, id);
                    let shown = changes.and_then(|changes| changes.work_diff());
                    match shown.and_then(|shown| Some((shown.conflicts.get(at)?, shown))) {
                        Some((conflict, shown)) => {
                            let of = shown.conflicts.len();
                            let name = |side| match conflict.label(side) {
                                name if name == "HEAD" => branch.clone(),
                                name => name,
                            };
                            one(&app.look, id, (at, of), conflict, name, room[0])
                        }
                        None => rune::el().h(HIGH),
                    }
                },
            );
        rune::col()
            .key(self.change_key(id))
            .size(room[0], room[1])
            .scroll(ScrollSpec::default())
            .pb(16.0)
            .child(rows)
    }
}

fn one(
    look: &Look,
    id: Id,
    (at, of): (usize, usize),
    conflict: &Conflict,
    name: impl Fn(Side) -> String,
    width: f32,
) -> El {
    let c = &look.colors;
    let keep = |side: Side, key: &str| {
        let name = format!("Keep {}", name(side));
        Button::new(look, format!("git/{id}/keep/{at}/{key}"), name)
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.do_with_changes(id, Deed::Settle(at, side));
            })
            .el()
    };
    let title = line(
        format!("Conflict {} of {of}", at + 1),
        style::SECTION,
        c.ink,
    );
    let place = line(format!("Line {}", conflict.line), style::META, c.quiet);
    let words = rune::row()
        .gap(8.0)
        .items_center()
        .child(title)
        .child(place);
    let ways = rune::row()
        .gap(6.0)
        .flex_wrap()
        .child(keep(Side::Ours, "ours"))
        .child(keep(Side::Theirs, "theirs"))
        .child(keep(Side::Both, "both"));
    let head = if width >= 620.0 {
        rune::row()
            .w_full()
            .items_center()
            .child(words)
            .child(rune::el().grow(1.0))
            .child(ways)
    } else {
        rune::col().w_full().gap(8.0).child(words).child(ways)
    };
    rune::col()
        .w_full()
        .child(head.px(16.0).py(12.0))
        .child(side(
            look,
            &name(Side::Ours),
            &conflict.our_lines,
            c.either(OURS),
        ))
        .child(rune::el().h(4.0))
        .child(side(
            look,
            &name(Side::Theirs),
            &conflict.their_lines,
            c.either(THEIRS),
        ))
}

/// The lines of one side under its name.
fn side(look: &Look, name: &str, lines: &[String], hue: Color) -> El {
    let c = &look.colors;
    let ground = hue.alpha(if c.dark { 0.13 } else { 0.08 });
    let code = lines.iter().take(MOST).map(|text| {
        let words = rune::text(text.clone())
            .font(style::CODE.lh(HIGH))
            .color(c.ink);
        rune::row().w_full().child(shifted(words, 0.0, true))
    });
    let nothing = lines
        .is_empty()
        .then(|| line("No lines", style::TEXT, c.quiet).h(HIGH));
    let more = lines.len().checked_sub(MOST).filter(|more| *more > 0);
    let more = more.map(|more| note(look, &format!("and {more} more lines")));
    rune::row()
        .w_full()
        .fill(ground)
        .child(rune::el().w(3.0).h_full().fill(hue))
        .child(
            rune::col()
                .grow(1.0)
                .min_w(0.0)
                .pl(13.0)
                .py(6.0)
                .child(line(name.to_owned(), style::SMALL, hue).pb(4.0))
                .children(code)
                .children(nothing)
                .children(more),
        )
}
