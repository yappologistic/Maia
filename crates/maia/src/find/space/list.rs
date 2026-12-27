//! What is in the folder, the biggest first, beside the ring.

use maia_base::names::shown;
use maia_base::say;
use maia_find::growth;
use maia_find::space::{Item, Key as Piece, percent};
use maia_ui::{Button, Inks, Kind, Look, check, dot, icons, line, spinner, style};
use rune::{Color, El, Tx};

use super::ring::shade;
use super::{LIST, SpaceUsed, on};
use crate::app::App;
use crate::dialog::News;
use crate::files::sign;
use crate::find::rows::{nothing, row, rows_alone};
use crate::panels::Id;

const HIGH: f32 = 34.0;
/// The ring and the list are no wider than this together: further apart, a size can't be followed
/// back to its name.
const WIDEST: f32 = 1120.0;
/// Below this width there is no ring: the list says the same.
const RING: f32 = 620.0;
const NUMBER: f32 = 76.0;
/// Below this one the names need the room of all but the sizes.
const SLIM: f32 = 400.0;
/// From this width of the list on there is room for a bar that shows how much a thing grew.
const BARS: f32 = 480.0;
const BAR: f32 = 56.0;

impl SpaceUsed {
    pub(super) fn contents(&self, app: &App, id: Id, [wide, high]: [f32; 2]) -> El {
        let look = &app.look;
        let wide = wide.min(WIDEST);
        // Past four hundred points a ring is no easier to read and only takes room from the list.
        let side = (wide * 0.36).min(high - 48.0).clamp(160.0, 400.0).round();
        let around = (side * 0.16).clamp(28.0, 48.0).round();
        let ring = (wide >= RING && self.space.count() > 0).then(|| {
            rune::col()
                .w(side + around * 2.0)
                .py(24.0)
                .items_center()
                .child(self.ring(app, id, side))
        });
        let list_wide = wide - ring.as_ref().map_or(0.0, |_| side + around * 2.0);
        let count = self.space.count();
        let list = if self.space.is_reading() {
            nothing(look, "Reading the folder…")
        } else if count == 0 {
            nothing(look, "This folder is empty")
        } else {
            rows_alone(
                app,
                LIST,
                count,
                self.space.cursor(),
                |_, _| HIGH,
                move |app, at| one(app, id, at, list_wide),
            )
        };
        let before = self.space.before().filter(|_| count > 0);
        let head = before.map(|before| self.orders(look, id, &before.label()));
        let both = rune::row().w(wide).items_stretch().children(ring).child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .children(head)
                .child(list),
        );
        rune::row().items_stretch().justify_center().child(both)
    }

    /// By what the list is in order, once there is a count from `before` to compare with.
    fn orders(&self, look: &Look, id: Id, before: &str) -> El {
        let order = |key: &str, label: String, by_change: bool| {
            Button::new(look, format!("{id}/space-by-{key}"), label)
                .kind(if by_change == self.space.is_by_change() {
                    Kind::Quiet
                } else {
                    Kind::Plain
                })
                .help("Changes the order", vec!["S".into()])
                .on_press(on(id, move |page, _, _| page.sort(by_change)))
                .el()
        };
        rune::row()
            .w_full()
            .px(18.0)
            .pt(10.0)
            .gap(4.0)
            .items_center()
            .justify_end()
            .child(order("size", "By Size".into(), false))
            .child(order("change", format!("By Change since {before}"), true))
    }
}

fn one(app: &App, id: Id, at: usize, wide: f32) -> El {
    let slim = wide < SLIM;
    let Some(page) = app.page_ref::<SpaceUsed>(id) else {
        return rune::el();
    };
    let Some(item) = page.space.row(at) else {
        return rune::el();
    };
    let look = &app.look;
    let here = at == page.space.cursor();
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    let name = shown(&item.name);
    // What takes nothing has no slice.
    let color = item.size.filter(|size| *size > 0);
    let color = color.map_or(Color::TRANSPARENT, |_| {
        shade(look, page.space.ring(), Some(at))
    });
    let size = match item.size {
        Some(size) => line(say::size(size), style::META, ink),
        None => spinner(look, 12.0, faint),
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "it is written as whole percents"
    )]
    let share = item.size.unwrap_or(0) as f32 / page.space.total().max(1) as f32;
    let number = |el: El, wide: f32| rune::row().w(wide).justify_end().child(el);
    let goes = if item.folder {
        rune::icon(&icons::CHEVRON_RIGHT, 13.0).color(faint)
    } else {
        rune::el().w(13.0)
    };
    let path = page.space.path(item);
    let row = row(look, HIGH, here);
    // The row of the slice under the pointer looks as if the pointer were at the row.
    let row = if !here && page.pointed == Some(Piece::Row(at)) {
        row.fill(look.colors.hover)
    } else {
        row
    };
    row.child(boxed(look, id, at, &name, page.space.is_checked(item)))
        .children((!slim).then(|| dot(color, 9.0)))
        .child(sign(look, &path, item.folder, 16.0))
        .child(
            line(name, style::TEXT, ink)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(
            (wide >= BARS)
                .then(|| grew(look, page, item, here))
                .flatten(),
        )
        .children(changed(look, page, item, here).filter(|_| !slim))
        .child(number(size, if slim { 58.0 } else { NUMBER }))
        .children((!slim).then(|| number(line(percent(share), style::META, faint), 40.0)))
        .children((!slim).then_some(goes))
        .on_press(on(id, move |page, _, _| page.enter(at)))
        .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
            app.in_page::<SpaceUsed>(id, |page, _| {
                // The pointer can be at the next row before it is said to have left this one.
                if over || page.pointed == Some(Piece::Row(at)) {
                    page.point_at(over.then_some(Piece::Row(at)))
                } else {
                    News::None
                }
            });
        })
}

/// The box that checks the row `at`, which stands for `name`.
fn boxed(look: &Look, id: Id, at: usize, name: &str, is_checked: bool) -> El {
    rune::row()
        .key("box")
        .size(24.0, HIGH)
        .items_center()
        .role("checkbox")
        .label(format!("Check {name}"))
        .checked(is_checked)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .on_press(on(id, move |page, _, _| page.toggle(at)))
        .child(check(look, is_checked, false))
}

/// How much an item changed since the earlier count.
fn changed(look: &Look, page: &SpaceUsed, item: &Item, here: bool) -> Option<El> {
    let change = page.space.change(item)?;
    let words = growth::change(change);
    let c = &look.colors;
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    // On the row with the keyboard the inks are those of the selection.
    let color = match words.as_str() {
        "same" => faint,
        _ if here => ink,
        _ if change > 0 => c.accent_text,
        _ => c.good,
    };
    Some(
        rune::row()
            .w(NUMBER)
            .justify_end()
            .child(line(words, style::META, color)),
    )
}

/// A bar for what an item takes beside what it took: what came since is in the accent, what went
/// is only outlined.
fn grew(look: &Look, page: &SpaceUsed, item: &Item, here: bool) -> Option<El> {
    let (then, now) = (page.space.earlier(item)?, item.size?);
    let c = &look.colors;
    let Inks { more: faint, .. } = look.colors.inks(here);
    #[expect(clippy::cast_precision_loss, reason = "a bar is a few points long")]
    let long = |size: u64| size as f32 / page.space.peak().max(1) as f32 * BAR;
    let kept = long(then.min(now));
    let part = rune::el().h(4.0).radius(look.corner(2.0));
    let rest = (long(then.max(now)) - kept).max(0.0);
    let rest = part.w(rest);
    let rest = if now > then {
        rest.fill(c.accent)
    } else {
        rest.border(1.0, c.good)
    };
    Some(
        rune::row()
            .w(BAR)
            .h(4.0)
            .radius(look.corner(2.0))
            .fill(c.press)
            .a11y_hidden()
            .child(
                rune::el()
                    .w(kept)
                    .h(4.0)
                    .radius(look.corner(2.0))
                    .fill(faint),
            )
            .child(rest),
    )
}
