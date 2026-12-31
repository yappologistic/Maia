//! The window, drawn from what it knows.

use maia_ui::{Dots, LISTS, Look, style};
use rune::{Cursor, Cx, Drag, El, Phase, Tx};

use crate::app::App;
use crate::beside::body;
use crate::chrome;
use crate::files;
use crate::find::filter_note;
use crate::frame::{Divider, Frame, Rect};
use crate::notice;
use crate::panel::Panel;
use crate::places::picker;
use crate::popup::popup;
use crate::terminal;

/// The whole window.
pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    app.engines.pictures.textures.begin();
    app.heed_text_scale(cx.system_text_scale());
    cx.zoom(app.zoom());
    // Scrolling to something and all that changes its place is there at once. What moves so that
    // it is not missed does so by a value of its own.
    cx.reduced_motion(!look.smooth);
    app.heed_calm(cx.system_reduced_motion());
    cx.focus_ring(2.0, 1.0, look.ring());
    if let Some(help) = look.help_look() {
        cx.help_look(help);
    }
    let size = cx.window_size();
    let frame = app.frame(size);
    let ground = app.ground(cx.window_backdrop(), &app.engines.bell.wake());
    let mut window = look
        .window(rune::el())
        .key("window")
        .size(size.0, size.1)
        .fill(ground)
        .on_window_focus(|app: &mut App, front, _: &mut Tx| app.in_front(front))
        .overlay_target(LISTS)
        .on_button(crate::input::button)
        .on_wheel(crate::input::wheel)
        .on_any_press(crate::input::pointed)
        .children(edges(look, &frame, app.dots()))
        .child(chrome::title(app, cx, &frame));
    if let Some(rect) = frame.side {
        window = window.child(chrome::side(app, rect));
    }
    let many = frame.panels.len() > 1;
    // Tabs of the panels at the top are in the bar.
    for (id, rect) in frame.strips.iter().filter(|(_, rect)| rect.y > 0.0) {
        if let Some(shown) = app.panels.get(*id) {
            window = window.child(chrome::strip_at(app, shown, *rect));
        }
    }
    for (id, rect) in &frame.panels {
        if let Some(shown) = app.panels.get(*id) {
            window = window.child(panel(app, shown, *rect, many));
        }
    }
    let shelf = if frame.side.is_none() {
        files::loose_shelf(app)
    } else {
        None
    };
    let window = window
        .children(frame.dividers.iter().map(|line| divider(app, line)))
        .children(frame.terminal.into_iter().flat_map(|rect| {
            let gap = Rect {
                y: rect.y - style::GAP,
                h: style::GAP,
                ..rect
            };
            [terminal::pane(app, rect), terminal::edge(app, gap, rect.h)]
        }))
        .children(app.picking.as_ref().map(|it| picker::bar(app, it, size)))
        .children(shelf)
        .children(app.loose_chip(&frame.panels))
        .children(app.viewer([size.0, size.1]))
        .child(notice::view(
            app,
            app.viewer_room(size).unwrap_or(frame.files),
            size,
        ))
        .children(app.page_beneath().map(|page| page.view(app, cx)))
        // Nothing under a dialog hears of a press while it is open.
        .children(app.over.dialog.as_ref().map(|dialog| {
            let dialog = dialog.view(app, cx);
            dialog.on_any_press(crate::input::pointed)
        }))
        .children(popup(app, cx, size))
        .children(files::right_tile(app))
        .children(chrome::docking(app, size))
        .children(app.hint_layer())
        .child(drawn_first());
    app.seek(window)
}

/// The lines around the panels and the terminal, where the style has them. They lie under the
/// tabs, since the one in front goes over the line into its panel.
fn edges<'a>(look: &'a Look, frame: &'a Frame, dots: Dots) -> impl Iterator<Item = El> + 'a {
    let panels = frame.panels.iter().map(|(_, rect)| *rect);
    let sheets = panels.chain(frame.terminal);
    sheets.filter_map(move |Rect { x, y, w, h }| look.layer_edge([x, y, w, h], dots))
}

/// Nothing to see: last in the window and drawn first. What lies over what, and so who gets a
/// click, is known to Rune by the order of drawing. It drops that order when it is the one of the
/// elements, and goes by where they are in memory instead, where a sheet that came back can be
/// behind the menu over it. With this the two are never the same.
fn drawn_first() -> El {
    rune::el()
        .key("drawn-first")
        .pin(Some(0.0), Some(0.0), None, None)
        .size(0.0, 0.0)
        .paint_order(-1)
        .inert()
        .a11y_hidden()
}

fn panel(app: &App, panel: &Panel, rect: Rect, many: bool) -> El {
    let look = &app.look;
    let c = &look.colors;
    let id = panel.id;
    let top = chrome::head_high(app, panel, rect);
    let faint = many && app.panels.active() != id;
    let note = (!panel.tab().hides_list()).then(|| filter_note(app, panel));
    let note = note.flatten();
    look.moves(rune::col().key(format!("panel/{id}")))
        .role("region")
        .label(app.title_of(panel.tab()))
        .pin(Some(rect.x), Some(rect.y), None, None)
        .size(rect.w, rect.h)
        .on_layout(move |app: &mut App, [_, _, wide, _]: [f32; 4]| {
            if let Some(panel) = app.panels.get_mut(id) {
                panel.wide = wide;
            }
        })
        .radius(look.corner(style::SHEET))
        .clip_rounded(look.corner(style::SHEET))
        .fill(c.sheet)
        .opacity(if faint {
            app.settings.inactive_opacity
        } else {
            1.0
        })
        .child(chrome::tools(app, panel, rect).instant_changes())
        .children(chrome::commands(app, panel, rect).map(El::instant_changes))
        .child(
            rune::el()
                .w_full()
                .h(1.0)
                .child(rune::el().w_full().h(look.hair()).fill(c.line)),
        )
        .child(body(app, panel, rect, top).instant_changes())
        // It hangs over the list, and so it is drawn after that.
        .children(note)
}

/// The room between two panels, which moves the line between them.
fn divider(app: &App, divider: &Divider) -> El {
    let c = &app.look.colors;
    let Rect { x, y, w, h } = divider.rect;
    let (way, stacked, [start, long]) = (divider.way.clone(), divider.stacked, divider.span);
    let even = way.clone();
    let half = if stacked { h } else { w } * 0.5;
    let line = if stacked {
        rune::el().size(36.0, 3.0)
    } else {
        rune::el().size(3.0, 36.0)
    };
    rune::row()
        .key(format!("divider/{:?}", divider.way))
        .pin(Some(x), Some(y), None, None)
        .size(w, h)
        .center()
        .hover_group()
        .cursor(if stacked {
            Cursor::ResizeRow
        } else {
            Cursor::ResizeColumn
        })
        .preserve_focus_on_press(true)
        .on_double_press(move |app: &mut App, _: &mut Tx| {
            if let Some(split) = app.panels.tree.at(&even) {
                split.set_ratio(0.5);
            }
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            let Some(split) = app.panels.tree.at(&way) else {
                return;
            };
            if drag.phase == Phase::Down {
                drag.data = split.ratio;
            }
            if drag.cancelled() {
                split.ratio = drag.data;
                return;
            }
            if drag.phase == Phase::Move {
                let at = if stacked {
                    drag.window_point()[1]
                } else {
                    drag.window_point()[0]
                };
                split.set_ratio((at - half - start) / (long - style::GAP).max(1.0));
                tx.instant();
            }
        })
        .child(line.radius(2.0).fill(c.accent).group_opacity(0.0, 1.0))
}
