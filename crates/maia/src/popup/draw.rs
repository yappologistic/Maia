//! The menus that are open, drawn over the window.

use maia_ui::{IconButton, Look, Menu, Slider, TextField, hairline, icons, line, style};
use rune::{Align, El, Side, Tx};

use super::lines::Sign;
use super::{Hook, Popup};
use crate::app::App;
use crate::list::STOPS;

/// The width of a menu, and of one that is searched: names of its lines and what they are in
/// stand beside each other in it.
const WIDE: f32 = 288.0;
const SEARCHED: f32 = 312.0;

/// The key of one of the menus of the popup `id`.
pub(super) fn level_key(id: u64, level: usize) -> String {
    format!("menu/{id}/{level}")
}

/// The key of the field in which a line is looked for.
pub(super) fn field_key(id: u64) -> String {
    format!("menu/{id}/search")
}

/// The menu that is open, over the whole window.
pub fn popup(app: &App, (wide, high): (f32, f32)) -> Option<El> {
    let popup = app.popup.as_ref()?;
    let mut layer = rune::el()
        .key("popup")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .modal_tx(true, |app: &mut App, _: &mut Tx| app.popup = None);
    let first = match &popup.hook {
        Hook::Under(key) => key.clone(),
        Hook::Point([x, y]) => {
            let hook = format!("menu/{}/at", popup.id);
            layer = layer.child(
                rune::el()
                    .key(hook.clone())
                    .pin(
                        Some(x.clamp(0.0, wide)),
                        Some(y.clamp(0.0, high)),
                        None,
                        None,
                    )
                    .size(1.0, 1.0),
            );
            hook
        }
    };
    for (at, level) in popup.levels.iter().enumerate() {
        let key = level_key(popup.id, at);
        let next = popup.levels.get(at + 1).map(|next| next.beside);
        let searched = at == 0 && popup.whole.searched;
        let menu = Menu::new(&app.look, key, &level.lines.items)
            .marked(level.marked)
            .open(next)
            .width(if searched { SEARCHED } else { WIDE }.min(wide - 16.0))
            .top(if searched {
                Some(top(app, popup))
            } else {
                (at == 0 && popup.whole.sized).then(|| size(app, popup))
            })
            .el(
                move |app: &mut App, line, tx: &mut Tx| app.menu_point(at, line, tx),
                move |app: &mut App, line, tx: &mut Tx| app.menu_choose(at, line, tx),
                move |app: &mut App, line, tx: &mut Tx| app.menu_pin(at, line, tx),
            );
        layer = layer.child(if at == 0 {
            menu.anchored_fit(first.clone(), Side::Bottom, Align::Start, 2.0)
        } else {
            let line = Menu::line_key(&level_key(popup.id, at - 1), level.beside);
            // Where there is no room beside each other, one opens over the other.
            if wide < WIDE + SEARCHED + 24.0 {
                menu.anchored_fit(line, Side::Bottom, Align::End, 2.0)
            } else {
                menu.anchored_fit(line, Side::Right, Align::Start, 3.0)
                    .mt(-Menu::RISE)
            }
        });
    }
    Some(layer)
}

/// How large the items are drawn, between the smallest pictures and the largest.
fn size(app: &App, popup: &Popup) -> El {
    let look = &app.look;
    let [.., least, _, most] = STOPS;
    let now = app.tab().settings.zoom.max(least);
    let slider = Slider::new(
        look,
        format!("menu/{}/size", popup.id),
        "Icon size",
        now,
        [least, most],
    )
    .step(0.01)
    .says(format!("{:.0} %", (now - least) / (most - least) * 100.0))
    .width(168.0)
    .el(|app: &mut App, to, _, _: &mut Tx| {
        app.set_zoom(to);
        let lines = app.view_lines();
        if let Some(popup) = &mut app.popup {
            popup.renew(lines, &app.saved.pinned_ctx);
        }
    });
    let row = rune::row()
        .w_full()
        .h(36.0)
        .px(8.0)
        .items_center()
        .justify_between()
        .child(line("Icon Size", style::TEXT, look.colors.ink))
        .child(slider);
    rune::col()
        .w_full()
        .child(row)
        .child(hairline(look))
        .child(rune::el().h(4.0))
}

/// The field, the row of signs, and what is said when nothing fits.
fn top(app: &App, popup: &Popup) -> El {
    let look = &app.look;
    let c = &look.colors;
    let typing = !popup.query.text.is_empty();
    let marked = popup.marked_key().unwrap_or_default();
    let field = TextField::new(look, field_key(popup.id), &popup.query, "Search this menu")
        .hint("Search")
        .icon(&icons::SEARCH)
        .bare()
        .follows(marked)
        .el(
            |app: &mut App| match &mut app.popup {
                Some(popup) => &mut popup.query,
                None => &mut app.nowhere,
            },
            |app: &mut App, _: &mut Tx| app.menu_typed(),
            |_: &mut App, _: &mut Tx| {},
        )
        .px(8.0);
    let signs = (!typing && !popup.whole.bar.is_empty()).then(|| {
        let signs = popup.whole.bar.iter().enumerate();
        let signs = signs.map(|(at, sign)| one_sign(look, popup, at, sign));
        rune::row()
            .key(format!("menu/{}/signs", popup.id))
            .w_full()
            .px(4.0)
            .py(4.0)
            .justify_between()
            .children(signs)
    });
    let nothing = typing
        && popup
            .levels
            .iter()
            .all(|level| level.lines.items.is_empty());
    let nothing = nothing.then(|| {
        rune::row().h(40.0).px(8.0).items_center().child(line(
            "Nothing here is called that",
            style::TEXT,
            c.quiet,
        ))
    });
    rune::col()
        .w_full()
        .child(field)
        .child(hairline(look))
        .children(signs.map(|signs| rune::col().w_full().child(signs).child(hairline(look))))
        .child(rune::el().h(4.0))
        .children(nothing)
}

fn one_sign(look: &Look, popup: &Popup, at: usize, sign: &Sign) -> El {
    let c = &look.colors;
    let key = format!("menu/{}/{}", popup.id, sign.command.info().id);
    let here = popup.sign == Some(at);
    let button = IconButton::new(look, key, sign.icon, sign.label.clone())
        .keys(sign.keys.clone())
        .size(32.0)
        .off(sign.off)
        .on_press(move |app: &mut App, tx: &mut Tx| app.menu_sign(at, tx))
        .el();
    if here { button.fill(c.hover) } else { button }
}
