//! The window, drawn from what it knows.

use maia_ui::{LISTS, dot, line, style};
use rune::{Anim, Cursor, Cx, Drag, El, Phase, Spring, Tx};

use crate::app::App;
use crate::beside::body;
use crate::chrome;
use crate::files;
use crate::frame::{Divider, Rect};
use crate::notice::Tone;
use crate::panel::Panel;
use crate::places::picker;
use crate::popup::popup;
use crate::terminal;

/// The whole window.
pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    let look = &app.look;
    let c = &look.colors;
    app.engines.pictures.textures.begin();
    cx.zoom(app.zoom());
    // Scrolling to something and all that changes its place is there at once. What moves so that
    // it is not missed does so by a value of its own.
    cx.reduced_motion(true);
    cx.focus_ring(2.0, 1.0, c.accent);
    let size = cx.window_size();
    let frame = app.frame(size);
    let mut window = rune::el()
        .key("window")
        .size(size.0, size.1)
        .fill(c.desk)
        .overlay_target(LISTS)
        .instant_changes()
        .motion(Spring::NONE)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT)
        .on_button(crate::input::button)
        .on_wheel(crate::input::wheel)
        .on_any_press(crate::input::pointed)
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
        .children(app.hand())
        .children(app.viewer([size.0, size.1]))
        .child(notices(app))
        // Nothing under a dialog hears of a press while it is open.
        .children(app.dialog.as_ref().map(|dialog| {
            let dialog = dialog.view(app, cx);
            dialog.on_any_press(crate::input::pointed)
        }))
        .children(popup(app, size))
        .children(files::right_tile(app))
        .children(chrome::docking(app, size))
        .children(app.hint_layer())
        .child(drawn_first());
    app.seek(window)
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
    let top = style::TOOLS + 1.0;
    let faint = many && app.panels.active() != id;
    rune::col()
        .key(format!("panel/{id}"))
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
        .child(chrome::tools(app, panel, rect))
        .child(rune::el().w_full().h(1.0).fill(c.line))
        .child(body(app, panel, rect, top))
}

/// The room between two panels, which moves the line between them.
fn divider(app: &App, divider: &Divider) -> El {
    let c = &app.look.colors;
    let Rect { x, y, w, h } = divider.rect;
    let (way, vertical, [start, long]) = (divider.way.clone(), divider.vertical, divider.span);
    let even = way.clone();
    let half = if vertical { h } else { w } * 0.5;
    let line = if vertical {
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
        .cursor(if vertical {
            Cursor::ResizeRow
        } else {
            Cursor::ResizeColumn
        })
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
                let at = if vertical {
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

/// What is said at the foot of the window.
fn notices(app: &App) -> El {
    let look = &app.look;
    let c = &look.colors;
    let all = app.notices.all().iter().map(|notice| {
        let id = notice.id;
        let mark = (notice.tone == Tone::Wrong).then(|| dot(c.danger, 8.0));
        let button = notice.offer.as_ref().map(|(label, command)| {
            let command = *command;
            maia_ui::Button::new(look, format!("offer/{id}"), label.clone())
                .kind(maia_ui::Kind::Quiet)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.notices.close(id);
                    app.run(command, tx);
                })
                .el()
        });
        let button = button.or_else(|| {
            let program = notice.missing?;
            let label = "How to Install";
            let button = maia_ui::Button::new(look, format!("offer/{id}"), label);
            let button = button.kind(maia_ui::Kind::Quiet);
            Some(
                button
                    .on_press(move |app: &mut App, _: &mut Tx| {
                        app.notices.close(id);
                        app.show_missing(program);
                    })
                    .el(),
            )
        });
        let pad = if button.is_some() { 5.0 } else { 14.0 };
        let row = rune::row()
            .key(format!("notice/{id}"))
            .h(40.0)
            .pl(14.0)
            .pr(pad)
            .gap(10.0)
            .items_center()
            .max_w(520.0)
            .role("status")
            .children(mark)
            .child(
                line(notice.words.clone(), style::TEXT, c.ink)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            )
            .children(button);
        look.float(row, style::MENU)
    });
    rune::col()
        .key("notices")
        .pin(Some(0.0), None, Some(0.0), Some(style::FOOT + 22.0))
        .items_center()
        .gap(8.0)
        .children(all)
}
