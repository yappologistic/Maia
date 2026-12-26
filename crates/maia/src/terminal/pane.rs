//! The card the terminal is on: its tabs, its search, and the pointer over its screen.

use maia_config::Command;
use maia_term::{Button as Held, MouseEvent, Place};
use maia_ui::{IconButton, Item, TextField, icons, line, style};
use rune::{Cursor, Drag, El, Phase, PointerButton, PointerEvent, Tx, WheelEvent};

use super::draw::{PAD, rows};
use super::keys::HELD;
use super::paste::paste;
use super::{FIND, SCREEN, modifiers};
use crate::app::App;
use crate::frame::Rect;
use crate::keys;
use crate::popup::Lines;

/// How high the terminal is before anyone drags its edge, and at least.
pub const USUAL: f32 = 240.0;
pub const LEAST: f32 = 90.0;

/// How high it is when it was `left` high before; nobody had one yet when that is nothing.
pub(super) fn height(left: f32) -> f32 {
    if left > 0.0 { left.max(LEAST) } else { USUAL }
}

/// The bar with the tabs, and how wide a tab is.
const HEAD: f32 = 34.0;
const TAB: [f32; 2] = [64.0, 200.0];
/// How wide the search is, and the room it leaves for the tabs or else takes from them.
const SEARCH: f32 = 330.0;
const BESIDE: f32 = 260.0;
/// Rows a notch of the wheel goes.
const NOTCH: f32 = 3.0;

/// The terminal at `rect`.
pub fn pane(app: &App, rect: Rect) -> El {
    let look = &app.look;
    let c = &look.colors;
    let round = look.corner(style::SHEET);
    let rim = if app.terminal.has_keys {
        c.accent.alpha(0.7)
    } else {
        c.accent.alpha(0.0)
    };
    let room = [rect.w, (rect.h - HEAD - 1.0).max(0.0)];
    rune::col()
        .key("terminal")
        .role("region")
        .label("Terminal")
        .pin(Some(rect.x), Some(rect.y), None, None)
        .size(rect.w, rect.h)
        .radius(round)
        .clip_rounded(round)
        .fill(c.sheet)
        .child(head(app, rect.w))
        .child(rune::el().w_full().h(1.0).fill(c.line))
        .child(screen(app, room))
        .child(
            rune::el()
                .key("terminal/rim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(round)
                .border(1.5, rim)
                .inert(),
        )
}

fn head(app: &App, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let count = app.terminal.shells.list().len();
    let searching = app.terminal.find.is_some();
    let narrow = searching && wide < SEARCH + BESIDE;
    // Where not even the search has room, the keys go from match to match.
    let least = searching && wide < SEARCH;
    let mut bar = rune::row()
        .key("terminal/head")
        .w_full()
        .h(HEAD)
        .pl(12.0)
        .pr(5.0)
        .gap(4.0)
        .items_center();
    if !narrow {
        bar = bar
            .child(
                rune::icon(&icons::TERMINAL, 15.0).color(if app.terminal.has_keys {
                    c.accent_text
                } else {
                    c.quiet
                }),
            )
            .child(tabs(app, count));
    }
    if searching {
        bar = bar.child(search(app, narrow, !least));
    }
    let find = |app: &mut App, tx: &mut Tx| app.run(Command::FindInTerminal, tx);
    let button = |key: &str, icon, label: &str, command| {
        IconButton::new(look, format!("terminal/{key}"), icon, label)
            .keys(keys::caps(&app.keymap, command))
            .size(26.0)
    };
    if !searching {
        bar = bar.child(
            button(
                "search",
                &icons::SEARCH,
                "Find in terminal",
                Command::FindInTerminal,
            )
            .on_press(find)
            .el(),
        );
    }
    let new = button("new", &icons::PLUS, "New terminal", Command::NewTerminal)
        .on_press(|app: &mut App, tx: &mut Tx| app.run(Command::NewTerminal, tx))
        .el();
    bar.children((!least).then_some(new)).child(
        button(
            "close",
            &icons::WINDOW_CLOSE,
            if count > 1 {
                "Close all terminals"
            } else {
                "Close terminal"
            },
            Command::TerminalPanel,
        )
        .on_press(|app: &mut App, tx: &mut Tx| app.close_terminals(tx))
        .el(),
    )
}

fn tabs(app: &App, count: usize) -> El {
    let look = &app.look;
    let c = &look.colors;
    let names = &app.terminal.names;
    let row = rune::row()
        .key("terminal/tabs")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .gap(2.0)
        .items_center()
        .scroll_x();
    if count < 2 {
        let name = names.first().map_or("Terminal", |name| name.full.as_str());
        return row
            .pl(4.0)
            .child(line(name, style::LABEL, c.quiet).shrink().min_w(0.0));
    }
    let front = app.terminal.shells.shown_index();
    let list = app.terminal.shells.list().iter().zip(names).enumerate();
    row.role("tablist")
        .label("Terminals")
        .children(list.map(|(at, (shell, name))| {
            let id = shell.id();
            let front = at == front;
            let ink = if front { c.ink } else { c.quiet };
            let close = IconButton::new(
                look,
                format!("terminal/close/{id}"),
                &icons::WINDOW_CLOSE,
                format!("Close terminal {}", at + 1),
            )
            .size(24.0)
            .on_press(move |app: &mut App, tx: &mut Tx| app.close_terminal(at, tx))
            .el()
            .group_opacity(if front { 0.7 } else { 0.0 }, 1.0);
            let body = rune::row()
                .key(format!("terminal/tab/{id}"))
                .h(26.0)
                .w(TAB[1])
                .shrink()
                .min_w(TAB[0])
                .pl(9.0)
                .pr(1.0)
                .gap(4.0)
                .items_center()
                .radius(look.corner(style::TINY + 1.0))
                .hover_group()
                .role("tab")
                .a11y_selected(front)
                .focusable(true)
                .child(
                    line(name.short.as_str(), style::LABEL, ink)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(close);
            let body = if front {
                body.fill(c.press)
            } else {
                body.hover_fill(c.hover)
            };
            look.told(body, &name.full, &[])
                .label(format!("{}, {} of {count}", name.full, at + 1))
                .press_on_down()
                .on_press(move |app: &mut App, tx: &mut Tx| app.show_terminal(at, tx))
                .on_middle_press(move |app: &mut App, tx: &mut Tx| app.close_terminal(at, tx))
        }))
}

/// The field to search what was printed, with how many times it is there.
fn search(app: &App, alone: bool, steps: bool) -> El {
    let look = &app.look;
    let c = &look.colors;
    let Some(edit) = &app.terminal.find else {
        return rune::el();
    };
    let shell = app.terminal.shells.front();
    let found = shell.and_then(|shell| shell.search.as_ref());
    let none = found.is_none_or(|search| search.matches().is_empty());
    let count = found
        .filter(|search| !search.query().is_empty())
        .map(|search| {
            line(
                search.count(),
                style::SMALL,
                if none { c.danger } else { c.quiet },
            )
            .key("terminal/count")
            .role("status")
        });
    let step = |key: &str, icon, label: &str, forward: bool| {
        IconButton::new(look, format!("terminal/{key}"), icon, label)
            .size(24.0)
            .off(none)
            .on_press(move |app: &mut App, _: &mut Tx| app.step_terminal_search(forward))
            .el()
    };
    let field = TextField::new(look, FIND, edit, "Find in terminal")
        .icon(&icons::SEARCH)
        .end(count)
        .el(
            |app: &mut App| match &mut app.terminal.find {
                Some(edit) => edit,
                None => &mut app.input.nowhere,
            },
            |app: &mut App, _: &mut Tx| app.terminal_query(),
            |_: &mut App, _: &mut Tx| {},
        );
    let field = rune::row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(field.grow(1.0).shrink().h(26.0));
    let steps = steps.then(|| {
        [
            step("before", &icons::CHEVRON_UP, "Match before", false),
            step("next", &icons::CHEVRON_DOWN, "Next match", true),
        ]
    });
    let row = rune::row()
        .key("terminal/searching")
        .gap(2.0)
        .items_center()
        .child(field)
        .children(steps.into_iter().flatten())
        .child(
            IconButton::new(
                look,
                "terminal/unsearch",
                &icons::WINDOW_CLOSE,
                "End search",
            )
            .size(24.0)
            .on_press(|app: &mut App, tx: &mut Tx| app.end_terminal_search(tx))
            .el(),
        )
        .child(rune::el().size(1.0, 16.0).mx(4.0).fill(c.line));
    if alone {
        row.grow(1.0).shrink().min_w(0.0)
    } else {
        row.w(SEARCH)
    }
}

fn screen(app: &App, room: [f32; 2]) -> El {
    let c = &app.look.colors;
    let over_link = app.terminal.link.is_some();
    let text = rune::el()
        .key("terminal/text")
        .pin(Some(PAD[0]), Some(PAD[1] * 0.5), Some(PAD[0]), Some(0.0))
        .children(rows(app))
        .instant_changes();
    rune::el()
        .key(SCREEN)
        .size(room[0], room[1])
        .clip_rounded(0.0)
        .fill(c.sheet)
        .role("application")
        .label("Terminal")
        .focusable(true)
        .no_focus_ring()
        .cursor(if over_link {
            Cursor::Pointer
        } else {
            Cursor::Text
        })
        .on_layout_tx(move |app: &mut App, _, _: &mut Tx| app.terminal.room = room)
        .on_focus_change(|app: &mut App, on, tx: &mut Tx| {
            app.terminal.has_keys = on;
            app.terminal.stir(tx.clock());
        })
        .pointer_buttons([PointerButton::Middle, PointerButton::Secondary])
        .on_drag(dragged)
        .on_pointer_move_local(moved)
        .on_hover_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                (app.terminal.pointer, app.terminal.link) = (None, None);
                app.terminal.seeks = false;
            }
        })
        .on_wheel(turned)
        .on_secondary_press(|app: &mut App, _, tx: &mut Tx| app.terminal_menu(tx))
        .child(text)
        .children(
            app.terminal
                .leads()
                .map(|(to, is_high)| leads(app, to, is_high)),
        )
}

/// Where a link leads whose words do not say it, on the other half of the screen than the link.
fn leads(app: &App, to: &str, is_high: bool) -> El {
    let look = &app.look;
    let [top, bottom] = [(!is_high).then_some(6.0), is_high.then_some(6.0)];
    rune::row()
        .key("terminal/leads")
        .pin(Some(6.0), top, None, bottom)
        .max_w(app.terminal.room[0] - 12.0)
        .h(26.0)
        .px(9.0)
        .items_center()
        .radius(look.corner(style::TINY + 1.0))
        .fill(look.colors.raised)
        .border(1.0, look.colors.line)
        .role("status")
        .child(line(to.to_owned(), style::META, look.colors.ink).shrink())
        .instant_changes()
}

/// The room between the files and the terminal, which is `high` now: it moves its upper edge.
pub fn edge(app: &App, rect: Rect, high: f32) -> El {
    let c = &app.look.colors;
    rune::row()
        .key("terminal/edge")
        .pin(Some(rect.x), Some(rect.y), None, None)
        .size(rect.w, rect.h)
        .center()
        .hover_group()
        .cursor(Cursor::ResizeRow)
        .on_drag(
            move |app: &mut App, drag: &mut Drag, tx: &mut Tx| match drag.phase {
                Phase::Down => drag.data = high,
                Phase::Move if !drag.cancelled() => {
                    app.terminal.height = (drag.data - drag.dy).max(LEAST);
                    tx.instant();
                }
                Phase::Up if drag.cancelled() => app.terminal.height = drag.data,
                Phase::Up if drag.clicks == 2 => app.terminal.height = USUAL,
                _ => {}
            },
        )
        .child(
            rune::el()
                .size(36.0, 3.0)
                .radius(2.0)
                .fill(c.accent)
                .group_opacity(0.0, 1.0),
        )
}

/// A point on the screen as one from its first cell.
fn from_first(x: f32, y: f32) -> [f32; 2] {
    [x - PAD[0], y - PAD[1] * 0.5]
}

fn held(button: PointerButton) -> Held {
    match button {
        PointerButton::Middle => Held::Middle,
        PointerButton::Secondary => Held::Right,
        _ => Held::Left,
    }
}

fn dragged(app: &mut App, drag: &mut Drag, tx: &mut Tx) {
    let (cell, button) = (app.terminal_cell(), tx.button());
    let at = from_first(drag.x, drag.y);
    let mods = tx.mods();
    let terminal = &mut app.terminal;
    let place = terminal.place(at, cell);
    let (column, row) = terminal.cell(at, cell);
    terminal.pointer = Some(at);
    let event = match drag.phase {
        Phase::Down => MouseEvent::Press(held(button)),
        Phase::Move => MouseEvent::Move(Some(held(button))),
        Phase::Up => MouseEvent::Release(held(button)),
    };
    if drag.phase == Phase::Down {
        app.type_in_terminal(tx);
        // A link opens instead of whatever else a click does.
        if button == PointerButton::Primary && mods.cmd {
            app.terminal.seeks = true;
            app.terminal.seek(cell);
            if let Some((_, goal)) = app.terminal.link.take() {
                app.terminal.pressed = None;
                return app.open_goal(goal);
            }
        }
    }
    let terminal = &mut app.terminal;
    let shell = terminal.shells.shown();
    // A program that asked for the mouse has it.
    if shell.is_some_and(|shell| !shell.mouse(event, column, row, modifiers(mods))) {
        app.select_in_terminal(drag, (button, mods.shift), place, tx);
    }
}

fn moved(app: &mut App, at: PointerEvent, tx: &mut Tx) {
    if at.pressing {
        return;
    }
    let cell = app.terminal_cell();
    let point = from_first(at.x, at.y);
    let mods = tx.mods();
    let terminal = &mut app.terminal;
    terminal.pointer = Some(point);
    let (column, row) = terminal.cell(point, cell);
    if let Some(shell) = terminal.shells.shown() {
        shell.mouse(MouseEvent::Move(None), column, row, modifiers(mods));
    }
    terminal.seeks = mods.cmd;
    if !terminal.seek(cell) {
        tx.live_only();
    }
}

fn turned(app: &mut App, wheel: WheelEvent, tx: &mut Tx) -> bool {
    let wheel = app.wheel_way(wheel);
    let cell = app.terminal_cell();
    let point = from_first(wheel.x, wheel.y);
    let terminal = &mut app.terminal;
    let far = match wheel.ticks {
        Some(notches) => notches * NOTCH,
        None => wheel.unrouted_dy.unwrap_or(wheel.dy) / cell[1],
    };
    terminal.turned += far;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "rows of a turn of the wheel"
    )]
    let rows = terminal.turned.trunc() as isize;
    if rows == 0 {
        tx.live_only();
        return true;
    }
    terminal.turned = terminal.turned.fract();
    let (column, row) = terminal.cell(point, cell);
    if let Some(shell) = terminal.shells.shown() {
        shell.wheel(rows, column, row, modifiers(wheel.mods));
    }
    terminal.stale = true;
    true
}

impl App {
    /// Marks text with the pointer, which is at `place`, or types what was marked last.
    fn select_in_terminal(
        &mut self,
        drag: &Drag,
        (button, is_shift): (PointerButton, bool),
        place: Place,
        tx: &mut Tx,
    ) {
        let terminal = &mut self.terminal;
        let Some(shell) = terminal.shells.shown() else {
            return;
        };
        match (drag.phase, button) {
            (Phase::Down, PointerButton::Primary) => {
                (terminal.pressed, terminal.stale) = (None, true);
                match drag.clicks {
                    1 if is_shift && shell.selection().is_some() => shell.select(place, true),
                    1 => {
                        shell.select_nothing();
                        terminal.pressed = Some(place);
                    }
                    2 => shell.select_word(place),
                    _ => shell.select_line(place),
                }
            }
            (Phase::Move, PointerButton::Primary) if drag.clicks == 1 => {
                let bottom = drag.h - PAD[1] * 0.5;
                terminal.pull = if drag.y < 0.0 {
                    1
                } else if drag.y > bottom {
                    -1
                } else {
                    0
                };
                terminal.draw_out(place);
            }
            (Phase::Up, PointerButton::Primary) => {
                (terminal.pull, terminal.pressed) = (0, None);
                if shell.selection().is_some() {
                    tx.offer_primary_selection(|app: &App| {
                        let shell = app.terminal.shells.front();
                        shell
                            .and_then(maia_term::Shell::selected_text)
                            .unwrap_or_default()
                    });
                }
            }
            (Phase::Down, PointerButton::Middle) => {
                tx.read_primary_selection(|app: &mut App, text, tx| {
                    if let Some(text) = text {
                        app.type_pasted(&text, tx);
                    }
                });
            }
            _ => {}
        }
    }

    fn terminal_menu(&mut self, tx: &mut Tx) {
        let mods = tx.mods();
        let Some(shell) = self.terminal.shells.shown() else {
            return;
        };
        // A program that asked for the mouse was told of the press.
        if !mods.shift && shell.pty().screen(|screen| screen.mouse().is_wanted()) {
            return;
        }
        let nothing = shell.selection().is_none();
        let act = |label: &str, icon, keys: &[&str], off| {
            let keys = keys.iter().map(|key| (*key).to_owned()).collect();
            Item::act(label).signed(icon).keyed(keys).off_when(off)
        };
        let mut lines = Lines::new();
        lines
            .line(
                act("Copy", &icons::COPY, &[HELD, &["C"]].concat(), nothing),
                App::copy_from_terminal,
            )
            .line(
                act(
                    "Paste",
                    &icons::CLIPBOARD_PASTE,
                    &[HELD, &["V"]].concat(),
                    false,
                ),
                |_, tx| paste(tx),
            )
            .line(act("Select All", &icons::LIST, &[], false), |app, _| {
                app.select_all_in_terminal();
            })
            .rule()
            .command(self, Command::FindInTerminal, Some(&icons::SEARCH))
            .command(self, Command::NewTerminal, Some(&icons::PLUS))
            .command(self, Command::CloseTerminal, Some(&icons::WINDOW_CLOSE));
        self.open_menu(lines, None, tx);
    }

    fn select_all_in_terminal(&mut self) {
        if let Some(shell) = self.terminal.shells.shown() {
            let all = shell.pty().screen(|screen| screen.everything());
            shell.select(all.from, false);
            shell.select(all.to, true);
            self.terminal.stale = true;
        }
    }
}
