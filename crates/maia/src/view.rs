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
    app.is_drawn();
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
        .children(edges(look, &frame, app.dots()));
    // In the style of macOS each panel has its toolbar, and the sidebar the window's buttons.
    let lead = look.is_mac().then(|| chrome::mac_lead(app, cx));
    if lead.is_none() {
        window = window.child(chrome::title(app, cx, &frame));
    }
    if let Some(rect) = frame.side.filter(|_| lead.is_none()) {
        window = window.child(chrome::side(app, rect));
    }
    let many = frame.panels.len() > 1;
    // Tabs of the panels at the top are in the bar.
    let strips = frame.strips.iter().filter(|_| lead.is_none());
    for (id, rect) in strips.filter(|(_, rect)| rect.y > 0.0) {
        if let Some(shown) = app.panels.get(*id) {
            window = window.child(chrome::strip_at(app, shown, *rect));
        }
    }
    for (id, rect) in &frame.panels {
        if let Some(shown) = app.panels.get(*id) {
            window = window.child(panel(app, shown, *rect, many, lead));
        }
    }
    // In the style of macOS it floats over them.
    if let Some(rect) = frame.side.filter(|_| lead.is_some()) {
        window = window.child(chrome::side(app, rect));
    }
    let shelf = if frame.side.is_none() {
        files::loose_shelf(app)
    } else {
        None
    };
    // In a picture the system's buttons are over the page that is on top, as on a screen.
    let open = app.over.dialog.as_deref();
    let top = if open.is_some_and(|open| open.is_page(look)) {
        2
    } else {
        usize::from(app.page_beneath().is_some())
    };
    let lights = |at: usize| lead.filter(|_| at == top).and(chrome::mac_lights(app));
    let window = window
        .children(frame.dividers.iter().map(|line| divider(app, line)))
        .children(
            frame
                .terminal
                .zip(frame.edge)
                .into_iter()
                .flat_map(|(rect, edge)| {
                    [terminal::pane(app, rect), terminal::edge(app, edge, rect.h)]
                }),
        )
        .children(app.picking.as_ref().map(|it| picker::bar(app, it, size)))
        .children(shelf)
        .children(lights(0))
        .children(app.loose_chip(&frame.panels))
        .children(app.viewer([size.0, size.1]))
        .child(notice::view(
            app,
            app.viewer_room(size).unwrap_or(frame.files),
            size,
        ))
        .children(app.quick_panel([size.0, size.1]))
        .children(app.page_beneath().map(|page| page.view(app, cx)))
        .children(lights(1))
        // Nothing under a dialog hears of a press while it is open.
        .children(app.over.dialog.as_ref().map(|dialog| {
            let dialog = dialog.view(app, cx);
            dialog.on_any_press(crate::input::pointed)
        }))
        .children(lights(2))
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

/// `panel` at `rect`, one of `many` or the only one. `lead` is what [`chrome::mac_lead`] says where
/// the window is in the style of macOS.
fn panel(app: &App, panel: &Panel, rect: Rect, many: bool, lead: Option<f32>) -> El {
    let look = &app.look;
    let c = &look.colors;
    let id = panel.id;
    let top = chrome::head_high(app, panel, rect);
    let faint = many && app.panels.active() != id;
    let note = (!panel.tab().hides_list()).then(|| filter_note(app, panel));
    let note = note.flatten();
    // There it reaches to the edges of the window, whose corners are the system's.
    let corner = if lead.is_some() {
        0.0
    } else {
        look.corner(style::SHEET)
    };
    let whole = look
        .moves(rune::col().key(format!("panel/{id}")))
        .role("region")
        .label(app.title_of(panel.tab()))
        .pin(Some(rect.x), Some(rect.y), None, None)
        .size(rect.w, rect.h)
        .on_layout(move |app: &mut App, [_, _, wide, _]: [f32; 4]| {
            if let Some(panel) = app.panels.get_mut(id) {
                panel.wide = wide;
            }
        })
        .radius(corner)
        .clip_rounded(corner)
        .fill(c.sheet)
        .opacity(if faint {
            app.settings.inactive_opacity
        } else {
            1.0
        });
    let whole = match lead {
        // Its toolbar lies over the list, which may go on beneath it.
        Some(lead) => {
            let under = if panel.under(look) > 0.0 { top } else { 0.0 };
            let head = chrome::mac_head(app, panel, rect, lead).key("head");
            return whole
                .child(
                    body(app, panel, rect, top)
                        .key("body")
                        .pin(Some(0.0), Some(top - under), None, None)
                        .instant_changes(),
                )
                .child(head.pin(Some(0.0), Some(0.0), None, None).instant_changes())
                .children(note);
        }
        None => whole
            .child(chrome::tools(app, panel, rect).instant_changes())
            .children(chrome::commands(app, panel, rect).map(El::instant_changes))
            .child(
                rune::el()
                    .w_full()
                    .h(1.0)
                    .child(rune::el().w_full().h(look.hair()).fill(c.line)),
            ),
    };
    whole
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
    let gap = divider.gap;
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
                split.set_ratio((at - gap / 2.0 - start) / (long - gap).max(1.0));
                tx.instant();
            }
        })
        // Where the two are close together the line between them is all that parts them.
        .children((gap < style::GAP).then(|| {
            let line = rune::el().fill(c.line).inert();
            if stacked {
                line.pin(Some(0.0), Some((h - gap) / 2.0), Some(0.0), None)
                    .h(gap)
            } else {
                line.pin(Some((w - gap) / 2.0), Some(0.0), None, Some(0.0))
                    .w(gap)
            }
        }))
        .child(line.radius(2.0).fill(c.accent).group_opacity(0.0, 1.0))
}
