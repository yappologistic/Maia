//! What is in the folder, the biggest first, beside the ring.

use maia_base::say;
use maia_find::growth;
use maia_find::space::{Item, Key as Piece, percent};
use maia_ui::{check, dot, icons, line, spinner, style};
use rune::{Color, El, Tx};

use super::ring::{SIDE, shade};
use super::{LIST, SpaceUsed, on};
use crate::app::App;
use crate::dialog::News;
use crate::find::rows::{self, inks, nothing, row, rows_alone};
use crate::panels::Id;

const HIGH: f32 = 34.0;
/// Below this width there is no ring: the list says the same.
const RING: f32 = 620.0;
const NUMBER: f32 = 76.0;
/// Below this one the names need the room of all but the sizes.
const SLIM: f32 = 400.0;

impl SpaceUsed {
    pub(super) fn contents(&self, app: &App, id: Id, [wide, _]: [f32; 2]) -> El {
        let look = &app.look;
        let ring = (wide >= RING && self.space.count() > 0).then(|| {
            rune::col()
                .w(SIDE + 56.0)
                .pt(24.0)
                .items_center()
                .child(self.ring(app, id))
        });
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
                move |app, at| one(app, id, at, wide < SLIM),
            )
        };
        let head = self.space.before().filter(|_| count > 0).map(|before| {
            let by_change = self.space.is_by_change();
            let order = |key: &str, label: String, on: bool, by_change: bool| {
                maia_ui::Button::new(look, format!("{id}/space-by-{key}"), label)
                    .kind(if on {
                        maia_ui::Kind::Quiet
                    } else {
                        maia_ui::Kind::Plain
                    })
                    .help("Changes the order", vec!["S".into()])
                    .on_press(on_sort(id, by_change))
                    .el()
            };
            rune::row()
                .w_full()
                .px(18.0)
                .pt(10.0)
                .gap(4.0)
                .items_center()
                .justify_end()
                .child(order("size", "By Size".into(), !by_change, false))
                .child(order(
                    "change",
                    format!("By Change since {}", before.label()),
                    by_change,
                    true,
                ))
        });
        rune::row().items_stretch().children(ring).child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .children(head)
                .child(list),
        )
    }
}

fn on_sort(id: Id, by_change: bool) -> impl Fn(&mut App, &mut Tx) + 'static {
    on(id, move |page, _, _| page.sort(by_change))
}

fn one(app: &App, id: Id, at: usize, slim: bool) -> El {
    let Some(page) = app.page_ref::<SpaceUsed>(id) else {
        return rune::el();
    };
    let Some(item) = page.space.row(at) else {
        return rune::el();
    };
    let look = &app.look;
    let here = at == page.space.cursor();
    let (ink, faint) = inks(look, here);
    let name = item.name.to_string_lossy().into_owned();
    let on_it = page.space.is_checked(item);
    let color = if page.space.is_by_change() {
        look.colors.faint
    } else {
        shade(look, Piece::Row(at))
    };
    let boxed = rune::row()
        .key("box")
        .size(24.0, HIGH)
        .items_center()
        .role("checkbox")
        .label(format!("Check {name}"))
        .checked(on_it)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .on_press(on(id, move |page, _, _| page.toggle(at)))
        .child(check(look, on_it, false));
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
    row(look, HIGH, here)
        .child(boxed)
        .children((!slim).then(|| dot(color, 9.0)))
        .child(rows::sign(look, &path, item.folder, 16.0))
        .child(
            line(name, style::TEXT, ink)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(changed(page, item, (ink, faint)).filter(|_| !slim))
        .child(number(size, if slim { 58.0 } else { NUMBER }))
        .children((!slim).then(|| number(line(percent(share), style::META, faint), 40.0)))
        .children((!slim).then_some(goes))
        .on_press(on(id, move |page, _, _| page.enter(at)))
        .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
            app.in_page::<SpaceUsed>(id, |page, _| {
                page.pointed = over.then_some(at).map(|at| {
                    let ring = page.space.ring();
                    let own = ring.slices.iter().any(|slice| slice.key == Piece::Row(at));
                    if own { Piece::Row(at) } else { Piece::Others }
                });
                News::Some
            });
        })
}

/// How much an item changed since the earlier count.
fn changed(page: &SpaceUsed, item: &Item, (ink, faint): (Color, Color)) -> Option<El> {
    let change = page.space.change(item)?;
    let words = growth::change(change);
    // On the row with the keyboard the inks are those of the selection.
    let color = if words == "same" { faint } else { ink };
    Some(
        rune::row()
            .w(NUMBER)
            .justify_end()
            .child(line(words, style::META, color)),
    )
}
