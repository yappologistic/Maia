//! The menus that are open, drawn over the window.

use maia_config::Command;
use maia_ui::{IconButton, Look, Menu, Slider, Style, TextField, Whence, icons, line, style};
use rune::{Align, Cx, El, Side, Tx};

use super::lines::Sign;
use super::{Hook, Popup};
use crate::app::App;
use crate::list::STOPS;

/// The width of a menu, and of one that is searched: names of its lines and what they are in
/// stand beside each other in it.
const WIDE: f32 = 288.0;
const SEARCHED: f32 = 312.0;
/// The room between a menu and the edge of the window.
const EDGE: f32 = 8.0;
/// The height of what is above the lines, with the line across under it.
const FIELD: f32 = style::HIGH + 5.0;
const SIGNS: f32 = 41.0;

/// The key of one of the menus of the popup `id`.
pub(super) fn level_key(id: u64, level: usize) -> String {
    format!("menu/{id}/{level}")
}

/// The key of the field in which a line is looked for.
pub(super) fn field_key(id: u64) -> String {
    format!("menu/{id}/search")
}

/// The menu that is open, in a window of this size. What holds it is a point: a press on what is
/// not in it is one beside the menu and closes it.
pub fn popup(app: &App, cx: &Cx<App>, (wide, high): (f32, f32)) -> Option<El> {
    let popup = app.over.popup.as_ref()?;
    // What it hangs on can go while it is open: a narrower bar has no such button, a file is no
    // longer listed. It has the keys all the same, so it must be seen.
    let hook = match &popup.hook {
        Hook::Under(key) | Hook::Item(key) if !is_drawn(cx, key) => &Hook::Point([EDGE, EDGE]),
        hook => hook,
    };
    let mut layer = app
        .look
        .goes(rune::el().key("popup"))
        .pin(Some(0.0), Some(0.0), None, None)
        .size(0.0, 0.0)
        .modal_tx(true, |app: &mut App, _: &mut Tx| app.over.popup = None)
        .modal_secondary_repost(true)
        .on_any_press(crate::input::pointed);
    let corner = format!("menu/{}/at", popup.id);
    let point = rune::el().key(corner.clone()).size(1.0, 1.0);
    layer = layer.children(match hook {
        Hook::Under(_) => None,
        Hook::Item(key) => Some(point.anchored(key.clone(), Side::Bottom, Align::Start, 1.0)),
        Hook::Point([x, y]) => {
            let (x, y) = (x.clamp(0.0, wide), y.clamp(0.0, high));
            Some(point.pin(Some(x), Some(y), None, None))
        }
    });
    // What stands over its lines stands on the same glass.
    let look = app.look.on_glass();
    let icons = |name: &str| app.program_icon(name);
    for (at, level) in popup.levels.iter().enumerate() {
        let key = level_key(popup.id, at);
        let next = popup.levels.get(at + 1).map(|next| next.beside);
        let searched = at == 0 && popup.whole.searched;
        let menu = Menu::new(&app.look, key, &level.lines.items)
            .icons(&icons)
            .marked(level.marked)
            .open(next)
            .left(
                popup
                    .levels
                    .get(at + 1)
                    .is_some_and(|next| next.marked.is_some()),
            )
            .width(if searched { SEARCHED } else { WIDE }.min(wide - 16.0))
            .top(if searched {
                Some(top(&look, popup))
            } else {
                (at == 0 && popup.whole.sized).then(|| size(app, &look, popup))
            })
            .el(
                move |app: &mut App, line, tx: &mut Tx| app.menu_point(at, line, tx),
                move |app: &mut App, line, tx: &mut Tx| app.menu_choose(at, line, tx),
                move |app: &mut App, line, tx: &mut Tx| app.menu_pin(at, line, tx),
            )
            .on_pointer_move_local(|app: &mut App, at, tx: &mut Tx| {
                app.menu_moved([at.window_x, at.window_y], tx);
            });
        let menu = app.look.slides_out(menu.mount_whole().shrink().min_h(0.0));
        let menu = if at == 0 {
            // As high as the menu is with all its lines, however few of them are found: what is
            // typed must not move it.
            let whole = rune::col()
                .h(height(popup, &app.look))
                .max_h(high - EDGE * 2.0)
                .child(menu);
            match hook {
                Hook::Under(key) => {
                    whole.anchored_fit(key.clone(), Side::Bottom, Align::Start, 2.0)
                }
                // Beside a point it moves up as far as it must to be seen whole.
                _ => whole.anchored(corner.clone(), Side::Right, Align::Start, 0.0),
            }
        } else {
            let line = Menu::line_key(&level_key(popup.id, at - 1), level.beside);
            // Where there is no room beside each other, one opens over the other.
            if wide < WIDE + SEARCHED + 24.0 {
                menu.anchored_fit(line, Side::Bottom, Align::End, 2.0)
            } else {
                // Over the edge of the one it belongs to a little, in the manner of Windows.
                // In that of macOS it begins where the lines of that one end.
                let apart = match app.look.style {
                    Style::Own => 3.0,
                    Style::Windows => -1.0,
                    Style::Mac => 0.0,
                };
                menu.anchored_fit(line, Side::Right, Align::Start, apart)
                    .mt(-Menu::rise(&app.look))
            }
        };
        let from = if at == 0 { Whence::Above } else { Whence::Left };
        layer = layer.child(app.look.drops(menu, from));
    }
    Some(layer)
}

fn is_drawn(cx: &Cx<App>, key: &str) -> bool {
    cx.window_layout_with(key, |_| ()).is_some()
}

/// `el` under or over the element `key`, or in the corner of the window once that is not drawn.
pub fn hung(cx: &Cx<App>, el: El, key: &str, side: Side) -> El {
    if is_drawn(cx, key) {
        el.anchored_fit(key, side, Align::Start, 4.0)
    } else {
        el.pin(Some(EDGE), Some(EDGE), None, None)
    }
}

/// The height of the first menu before anything is typed.
fn height(popup: &Popup, look: &Look) -> f32 {
    let whole = &popup.whole;
    let field = (whole.searched || whole.sized).then_some(FIELD);
    let line = (whole.searched && look.is_windows()).then_some(look.hair());
    let field = field.map(|field| field - line.unwrap_or_default());
    // As in the menus of Windows, each has its name under it there.
    let words = if look.is_windows() {
        IconButton::WORD
    } else {
        0.0
    };
    let signs = (!whole.bar.is_empty()).then_some(SIGNS + words);
    Menu::height(look, &popup.all.items) + field.unwrap_or_default() + signs.unwrap_or_default()
}

/// How large the items are drawn, between the smallest pictures and the largest.
fn size(app: &App, look: &Look, popup: &Popup) -> El {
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
        if let Some(popup) = &mut app.over.popup {
            popup.renew(lines, &app.saved.pinned_ctx);
        }
    });
    let row = rune::row()
        .w_full()
        .h(style::HIGH)
        .px(8.0)
        .items_center()
        .justify_between()
        .child(line("Icon Size", style::TEXT, look.colors.ink))
        .child(slider);
    rune::col()
        .w_full()
        .child(row)
        .child(Menu::top_rule(look))
        .child(rune::el().h(4.0))
}

/// The field, the row of signs, and what is said when nothing fits.
fn top(look: &Look, popup: &Popup) -> El {
    let c = &look.colors;
    let typing = !popup.query.text.is_empty();
    let marked = popup.marked_key().unwrap_or_default();
    let field = TextField::new(look, field_key(popup.id), &popup.query, "Search this menu")
        .hint("Search")
        .icon(&icons::SEARCH)
        .bare()
        .follows(marked)
        .el(
            |app: &mut App| match &mut app.over.popup {
                Some(popup) => &mut popup.query,
                None => &mut app.input.nowhere,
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
        // In the manner of Windows there are fewer lines: a field is seen to be one without.
        .children((!look.is_windows()).then(|| Menu::top_rule(look)))
        .children(signs.map(|signs| {
            rune::col()
                .w_full()
                .child(signs)
                .child(Menu::top_rule(look))
        }))
        .child(rune::el().h(4.0))
        .children(nothing)
}

fn one_sign(look: &Look, popup: &Popup, at: usize, sign: &Sign) -> El {
    let c = &look.colors;
    let key = format!("menu/{}/{}", popup.id, sign.command.info().id);
    let here = popup.sign == Some(at);
    // The whole name of that has no room under its sign. What is read there is also said.
    let (word, label) = match sign.command {
        Command::Trash if look.is_windows() => ("Delete", format!("Delete: {}", sign.label)),
        _ => (sign.label.as_str(), sign.label.clone()),
    };
    let button = IconButton::new(look, key, sign.icon, label)
        .keys(sign.keys.clone())
        .size(32.0)
        .word(look.is_windows().then(|| word.to_owned()))
        .off(sign.off)
        .on_press(move |app: &mut App, tx: &mut Tx| app.menu_sign(at, tx))
        .el();
    if here { button.fill(c.hover) } else { button }
}
