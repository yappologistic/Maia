//! The tabs of a panel.

use std::f32::consts::FRAC_PI_2;

use maia_config::Command;
use maia_ui::{Dots, IconButton, Look, icons, line, spinner, style};
use rune::{Color, Drag, El, Phase, Shape, Tx};

use crate::app::App;
use crate::files;
use crate::frame::Rect;
use crate::keys;
use crate::panel::Panel;
use crate::tab::Tab;

/// The least a tab is drawn at and its width where there is room, and that of a pinned one.
const OWN: [f32; 2] = [72.0, 190.0];
const PINNED: f32 = 38.0;
const HIGH: f32 = 30.0;
/// The most a tab in front is high in the manner of Windows, where it reaches down to its panel,
/// and what the others and the buttons beside them stay above that.
const JOINED: f32 = 35.0;
pub(super) const ABOVE: f32 = 3.0;
/// The curves in which the one in front goes over into its panel there.
const CURVE: f32 = 6.0;
/// Between two tabs, and a button after them with the room before it.
const GAP: f32 = 2.0;
const BUTTON: f32 = 32.0;
/// How large its sign is.
const SIGN: f32 = 14.0;
/// A tab narrower than this has its cross only while it is in front, and all the room for its
/// name else.
const ROOMY: f32 = 140.0;
/// The share of a full strip that the one in front has, to be read, and the most of it.
const FRONT: f32 = 0.4;
const READ: f32 = 160.0;

/// How wide the tabs of a strip are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widths {
    /// The one in front.
    front: f32,
    /// The others that are not pinned.
    others: f32,
    /// Whether there is not room for all of them, so that they scroll.
    scroll: bool,
    /// Whether those that are pinned are narrower than the others.
    pinned: bool,
}

/// The least and the most that a tab with a name is wide. In the manner of Windows they are a
/// little wider, as those of its own programs are.
fn limits(look: &Look) -> [f32; 2] {
    if look.is_windows() {
        [look.seen(100.0), look.seen(240.0)]
    } else {
        OWN
    }
}

impl Widths {
    /// Tabs that are all as wide as each other.
    pub(super) const fn even(each: f32) -> Self {
        Self {
            front: each,
            others: each,
            scroll: false,
            pinned: false,
        }
    }

    /// Those of `free` tabs that are not pinned beside `pins` that are, in `room` points. None is
    /// less than the first of `limits` wide, nor more than the second.
    fn new(free: usize, pins: usize, room: f32, limits: [f32; 2]) -> Self {
        let [least, most] = limits;
        let (free, pins) = (free.max(1) as f32, pins as f32);
        let room = room - BUTTON - pins * (PINNED + GAP) - free * GAP;
        let each = (room / free).min(most);
        if each >= ROOMY || free < 2.0 {
            return Self {
                front: each.max(least),
                others: each.max(least),
                scroll: each < least,
                pinned: true,
            };
        }
        let others = free - 1.0;
        let spare = room - least * others;
        let front = (room * FRONT).min(READ).min(spare).max(each).max(least);
        let each = (room - front) / others;
        Self {
            front,
            others: each.max(least),
            scroll: each < least - 0.1,
            pinned: true,
        }
    }

    fn of(self, panel: &Panel, at: usize) -> f32 {
        match panel.tabs().get(at) {
            Some(tab) if tab.pinned && self.pinned => PINNED,
            _ if at == panel.front() => self.front,
            _ => self.others,
        }
    }
}

/// Widths that stay as they are while the pointer closes one tab after the other, so that the
/// next cross comes under it.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    widths: Widths,
    /// How many tabs there were.
    count: usize,
}

/// A tab in front: its number, its place, and how wide its panel was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Revealed(u64, usize, f32);

/// The tabs of `panel` at `rect`.
pub fn strip_at(app: &App, panel: &Panel, rect: Rect) -> El {
    // One that stands on its panel leaves the round corner of that free, with its own curve.
    let look = &app.look;
    let before = if look.is_windows() && look.round {
        look.corner(style::SHEET) + CURVE
    } else {
        0.0
    };
    look.moves(rune::row().key(format!("strip/{}", panel.id)))
        .pin(Some(rect.x), Some(rect.y), None, None)
        .h(rect.h)
        .max_w(rect.w)
        .items_center()
        .on_secondary_press({
            let id = panel.id;
            move |app: &mut App, _, tx: &mut Tx| app.strip_menu(id, tx)
        })
        .on_hover_change({
            let id = panel.id;
            move |app: &mut App, is_on: bool, _: &mut Tx| {
                if let Some(panel) = app.panels.get_mut(id).filter(|_| !is_on) {
                    panel.held = None;
                }
            }
        })
        .child(strip(app, panel, rect.w, before).instant_changes())
}

/// The tabs of `panel` in `room` points, of which the first stands `before` points from the edge,
/// the button for another, and one for the list of all tabs where not all of them are to be seen.
fn strip(app: &App, panel: &Panel, room: f32, before: f32) -> El {
    let look = &app.look;
    let is_windows = look.is_windows();
    // The curve of the last tab, which is a little wider than the gap before the button.
    let after = if is_windows { CURVE } else { 0.0 };
    let room = room - before - after;
    let count = panel.tabs().len();
    let pins = panel.tabs().iter().filter(|tab| tab.pinned).count();
    let held = panel.held.filter(|held| count < held.count);
    let widths = held.map_or_else(
        || Widths::new(count - pins, pins, room, limits(look)),
        |held| held.widths,
    );
    let id = panel.id;
    let tabs = (0..count).map(|at| tab(app, panel, at, widths));
    let all = widths.scroll.then(|| {
        let list = Command::TabSearch;
        IconButton::new(
            look,
            format!("all-tabs/{id}"),
            &icons::CHEVRON_DOWN,
            "All tabs",
        )
        .keys(keys::caps(&app.keymap, list))
        .size(28.0)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(list, tx);
        })
        .el()
    });
    let more = IconButton::new(look, format!("new-tab/{id}"), &icons::PLUS, "New tab")
        .keys(keys::caps(&app.keymap, Command::NewTab))
        .size(28.0)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(Command::NewTab, tx);
        })
        .el();
    let beside = |button: El| {
        if is_windows {
            button.mb(ABOVE + 1.0)
        } else {
            button
        }
    };
    let list = rune::row()
        .key(format!("tabs/{id}"))
        .role("tablist")
        .shrink()
        .min_w(0.0)
        .gap(GAP)
        .items_center()
        .scroll_x()
        .children(tabs);
    let whole = rune::row().w_full().gap(4.0);
    let (list, whole) = if is_windows {
        // The curves are within what scrolls, which would cut them off.
        let list = list.h_full().items_end().pl(before).pr(after);
        (list, whole.h_full().items_end())
    } else {
        (list, whole.items_center())
    };
    whole
        .child(list)
        .child(beside(more))
        .children(all.map(beside))
}

/// The folder that `tab` is in, when another tab of `panel` with another folder has its title.
fn told_apart(app: &App, panel: &Panel, tab: &Tab) -> Option<String> {
    let title = app.title_of(tab);
    let mut others = panel.tabs().iter();
    let is_shared = others.any(|other| other.path != tab.path && app.title_of(other) == title);
    let above = tab.path.parent().filter(|_| is_shared && tab.is_real())?;
    Some(app.name_of_path(above))
}

/// One tab of a strip.
struct Shown<'a> {
    app: &'a App,
    panel: &'a Panel,
    tab: &'a Tab,
    is_front: bool,
    /// Whether a line stands after it.
    is_parted: bool,
    width: f32,
}

/// The colour of the sign of a tab. In the manner of Windows the ones behind have no ground of their
/// own, and the faintest ink can hardly be seen on the window's.
fn sign_ink(look: &Look, is_front: bool) -> Color {
    let c = &look.colors;
    match (is_front, look.is_windows()) {
        (true, _) => c.accent_text,
        (false, true) => c.quiet,
        (false, false) => c.faint,
    }
}

impl Shown<'_> {
    /// Its sign, and in its place how far the work in its folder is.
    fn sign(&self) -> El {
        let (app, look, tab) = (self.app, &self.app.look, self.tab);
        let c = &look.colors;
        if tab.is_busy() && !tab.is_real() {
            return spinner(look, 14.0, c.quiet);
        }
        let work = tab.is_real().then(|| files::work_into(app, &tab.path));
        if let Some(share) = work.flatten() {
            return super::kinds::share(look, share);
        }
        let icon = app.icon_of(tab);
        // A page and what a search fills stand on a folder that they are not.
        let is_place = tab.smart.is_none() && !tab.hides_list();
        let own = is_place.then(|| app.place_sign(&tab.path, icon, SIGN));
        own.flatten()
            .unwrap_or_else(|| rune::icon(icon, SIGN).color(sign_ink(look, self.is_front)))
    }

    /// Its title, and the folder it is in where another has the same.
    fn name(&self, title: String) -> El {
        let c = &self.app.look.colors;
        let ink = if self.is_front {
            self.app.title_ink()
        } else {
            c.quiet
        };
        let within = told_apart(self.app, self.panel, self.tab);
        // It gives way before the name does.
        let within = within
            .filter(|_| self.width >= ROOMY)
            .map(|above| line(above, style::META, c.quiet).shrink_by(9.0).min_w(0.0));
        rune::row()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(6.0)
            .items_center()
            .child(self.title(title, ink))
            .children(within)
    }

    fn title(&self, title: String, ink: Color) -> El {
        let look = &self.app.look;
        let title = line(title, look.label(), ink);
        if look.is_windows() {
            title.truncate_fade()
        } else {
            title.shrink().min_w(0.0)
        }
    }

    /// The tab, with `close` at its end.
    fn body(&self, close: Option<El>) -> El {
        let (app, look, tab) = (self.app, &self.app.look, self.tab);
        let c = &look.colors;
        let title = app.title_of(tab);
        let name = (!tab.pinned).then(|| self.name(title.clone()));
        let mut body = rune::row()
            .key(format!("tab/{}", tab.id))
            .size(self.width, HIGH)
            .pl(if tab.pinned { 0.0 } else { 10.0 })
            .pr(match (tab.pinned, close.is_some()) {
                (true, _) => 0.0,
                (_, true) => 3.0,
                (_, false) => 8.0,
            })
            .gap(7.0)
            .items_center()
            .radius(look.corner(style::TAB))
            .hover_group()
            .role("tab")
            .label(title)
            .a11y_selected(self.is_front)
            .focusable(true)
            .focus_ring(2.0, -2.0, look.ring())
            .child(self.sign())
            .children(name)
            .children(close);
        if tab.pinned {
            body = body.justify_center();
        }
        if tab.is_real() {
            body = look.helped(body, app.short(&tab.path));
        }
        body = if look.is_windows() {
            self.standing(body)
        } else if self.is_front {
            look.outlined(body.fill(c.sheet))
                .shadow(1.0, 3.0, c.shadow.alpha(c.shadow.a * 0.35))
        } else {
            body.hover_fill(c.hover)
        };
        if tab.smart.is_none() {
            let target = files::Target::Tab(tab.id, tab.path.clone());
            body = files::lands(app, body, target);
        }
        body
    }
}

impl Shown<'_> {
    /// `body` in the manner of Windows: the one in front is a sheet with the panel below it, and
    /// thin lines part the others.
    fn standing(&self, body: El) -> El {
        let look = &self.app.look;
        let c = &look.colors;
        let (panel, tab) = (self.panel.id, self.tab.id);
        // The one in front hears of it too: it may have been pointed at before it came there.
        let body = body.on_hover_change(move |app: &mut App, is_on: bool, _: &mut Tx| {
            if let Some(panel) = app.panels.get_mut(panel) {
                if is_on {
                    panel.pointed = Some(tab);
                } else if panel.pointed == Some(tab) {
                    panel.pointed = None;
                }
            }
        });
        if self.is_front {
            let corner = look.corner(style::TAB);
            return body
                .h(JOINED)
                .corners([corner, corner, 0.0, 0.0])
                .fill(c.sheet)
                .border_sides([1.0, 1.0, 0.0, 1.0], look.edge())
                .children(curves(look, self.app.dots()));
        }
        let part = self.is_parted.then(|| {
            rune::el()
                .pin(None, Some((HIGH - 14.0) / 2.0), Some(-1.5), None)
                .size(look.hair(), 14.0)
                .fill(c.line)
                .inert()
        });
        body.mb(ABOVE)
            .hover_fill(c.hover)
            .press_fill(c.press)
            .children(part)
    }
}

/// The two curves at the feet of the tab in front, in which its sides go over into the edge of the
/// panel below: a sheet that is one with it. There are none where corners are straight.
fn curves(look: &Look, dots: Dots) -> impl Iterator<Item = El> {
    let (sheet, edge) = (look.colors.sheet, look.edge());
    let foot = Foot::new(dots);
    let sides = look.round.then_some([false, true]);
    sides.into_iter().flatten().map(move |is_right| {
        let [ground, line] = foot.outlines(is_right);
        let ground = ground.into_iter().map(|at| at.map(|it| dots.points(it)));
        let line = line.into_iter().map(|at| at.map(|it| dots.points(it)));
        let shape = Shape::new()
            .fill(ground.collect::<Vec<_>>(), sheet)
            .fill(line.collect::<Vec<_>>(), edge);
        let out = dots.points(foot.curve);
        let curve = rune::el()
            .size(dots.points(foot.wide()), out)
            .shape(shape)
            .inert()
            .a11y_hidden();
        if is_right {
            curve.pin(None, None, Some(-out), Some(0.0))
        } else {
            curve.pin(Some(-out), None, None, Some(0.0))
        }
    })
}

/// One of them in dots of the screen, drawn over the last of the side of the tab, which is
/// straight. The lines it joins are whole dots thick, and so it meets them.
#[derive(Clone, Copy, Debug)]
struct Foot {
    /// How far it reaches out from the tab, and up from its end.
    curve: f32,
    /// How thick the lines are.
    line: f32,
}

impl Foot {
    fn new(dots: Dots) -> Self {
        Self {
            curve: dots.at(CURVE),
            line: dots.line(),
        }
    }

    fn wide(self) -> f32 {
        self.curve + self.line
    }

    /// The outline of what is one with the panel in such a curve, and of the line along it.
    fn outlines(self, is_right: bool) -> [Vec<[f32; 2]>; 2] {
        /// Corners of the quarter of a circle.
        const STEPS: u8 = 8;
        let Self { curve, line } = self;
        let wide = self.wide();
        let at = |[x, y]: [f32; 2]| [if is_right { wide - x } else { x }, y];
        let arc = |radius: f32| -> Vec<[f32; 2]> {
            let turns = (0..=STEPS).map(|step| f32::from(step) / f32::from(STEPS) * FRAC_PI_2);
            let points = turns.map(|turn| [line + radius * turn.cos(), radius * turn.sin()]);
            points.chain([[0.0, radius]]).map(at).collect()
        };
        let (inner, outer) = (arc(curve - line), arc(curve));
        let corners = [[0.0, curve], [wide, curve], [wide, 0.0]].map(at);
        let ground = inner.iter().copied().chain(corners).collect();
        let line = inner.into_iter().chain(outer.into_iter().rev()).collect();
        [ground, line]
    }
}

/// Whether a line parts the tab at `at` from the one after it: not beside the one in front, which
/// has edges, nor beside the one `pointed` at, which has a ground. The last one has a line too:
/// without it nobody sees where it ends, and the button after it seems to stand far from the tabs.
fn is_parted(at: usize, front: usize, pointed: Option<usize>) -> bool {
    let beside = |other: usize| other == at || other == at + 1;
    !beside(front) && !pointed.is_some_and(beside)
}

/// How wide each of `count` tabs is that share `room`, and whether that is too little for all.
pub(super) fn crowded(count: usize, room: f32) -> (f32, bool) {
    let each = (room / count.max(1) as f32).max(OWN[0]);
    (each, each * count as f32 > room + 0.5)
}

/// The tab at `at` in `panel`, and what the pointer does with it.
fn tab(app: &App, panel: &Panel, at: usize, widths: Widths) -> El {
    let Some(tab) = panel.tabs().get(at) else {
        return rune::el();
    };
    let (id, tab_id) = (panel.id, tab.id);
    let pointed = panel.pointed;
    let pointed = pointed.and_then(|id| panel.tabs().iter().position(|tab| tab.id == id));
    let shown = Shown {
        app,
        panel,
        tab,
        is_front: panel.front() == at,
        is_parted: is_parted(at, panel.front(), pointed),
        width: widths.of(panel, at),
    };
    let held = Held {
        widths,
        count: panel.tabs().len(),
    };
    let shut = shuts(id, tab_id, held);
    let has_cross = !tab.pinned && (shown.is_front || shown.width >= ROOMY);
    let close = has_cross.then(|| {
        let key = format!("close-tab/{tab_id}");
        IconButton::new(&app.look, key, &icons::WINDOW_CLOSE, "Close tab")
            .size(24.0)
            .on_press(shut)
            .el()
            .group_opacity(if shown.is_front { 0.7 } else { 0.0 }, 1.0)
    });
    let body = shown.body(close);
    played(panel, tab, widths, body)
}

/// Closes the tab `tab_id` of the panel `id`, after which the others stay as wide as they are.
fn shuts(id: u64, tab_id: u64, held: Held) -> impl Fn(&mut App, &mut Tx) + Copy + 'static {
    move |app: &mut App, _: &mut Tx| {
        app.shut_tab(id, tab_id);
        if let Some(panel) = app.panels.get_mut(id) {
            panel.held = Some(held);
        }
    }
}

/// `body`, the tab `tab` of `panel`, with what the pointer does with it.
pub(super) fn played(panel: &Panel, tab: &Tab, widths: Widths, body: El) -> El {
    let (id, tab_id) = (panel.id, tab.id);
    let held = Held {
        widths,
        count: panel.tabs().len(),
    };
    let shut = shuts(id, tab_id, held);
    body.press_on_down()
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.show_tab(id, tab_id, tx);
        })
        .on_middle_press(move |app: &mut App, tx: &mut Tx| {
            // A pin holds a tab against a slip of the hand.
            let tabs = app.panels.get(id).map(Panel::tabs).unwrap_or_default();
            if !tabs.iter().any(|tab| tab.id == tab_id && tab.pinned) {
                shut(app, tx);
            }
        })
        .on_double_press(move |app: &mut App, _: &mut Tx| {
            let tab = app.tab_of(id).filter(|tab| tab.id == tab_id);
            if let Some(tab) = tab.filter(|tab| tab.is_real()) {
                app.properties_of(vec![tab.path.clone()]);
            }
        })
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.panels.focus(id);
            app.show_tab(id, tab_id, tx);
            app.tab_menu(tx);
        })
        .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            app.dock_drag(id, tab_id, drag, tx);
            // Among its neighbours, not on its way to a panel.
            let within = drag.y > -HIGH && drag.y < 2.0 * HIGH;
            // With Ctrl it stays where it is, and one like it goes.
            if drag.phase == Phase::Move && within && !keys::dragging(tx.mods()).0 {
                app.drag_tab(id, tab_id, drag.x, widths);
            }
        })
}

impl App {
    /// Scrolls to a tab that has come to the front or to another place.
    pub fn reveal_tabs(&mut self, tx: &mut Tx) {
        for panel in self.panels.iter_mut() {
            let tab = panel.tab().id;
            let now = Some(Revealed(tab, panel.front(), panel.wide));
            if panel.revealed != now {
                panel.revealed = now;
                tx.scroll_into_view_in(format!("tabs/{}", panel.id), format!("tab/{tab}"));
            }
        }
    }

    /// Moves the tab `tab` when the pointer that carries it is past one of its neighbours. `x` is
    /// where the pointer is, from the tab's left edge.
    fn drag_tab(&mut self, panel: u64, tab: u64, x: f32, widths: Widths) {
        let Some(panel) = self.panels.get_mut(panel) else {
            return;
        };
        let Some(at) = panel.tabs().iter().position(|known| known.id == tab) else {
            return;
        };
        // Halfway into the next one, so that it does not jump back and forth.
        if at > 0 && x < -0.5 * widths.of(panel, at - 1) {
            panel.shift(at, at - 1);
        } else if x > widths.of(panel, at) + 0.5 * widths.of(panel, at + 1) {
            panel.shift(at, at + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use maia_theme::{Behind, OF_WINDOWS, contrast};
    use maia_ui::Style;

    use super::*;

    #[test]
    fn the_signs_of_all_tabs_can_be_seen_on_mica_too() {
        for (id, ends) in [
            (OF_WINDOWS.0, [0xb0b0b0, 0xffffff]),
            (OF_WINDOWS.1, [0x000000, 0x505050]),
        ] {
            let theme = maia_theme::by_id(id);
            for colors in [theme.colors(), theme.over(Behind::Material, 0.0)] {
                let look = Look {
                    style: Style::Windows,
                    ..Look::new(colors)
                };
                let desk = look.colors.ground;
                for behind in ends {
                    let ground = Color::srgb(behind).mix(desk.alpha(1.0), desk.a);
                    let seen = contrast(sign_ink(&look, false), ground);
                    assert!(seen >= 3.0, "{id} on {behind:x}: {seen:.2}");
                }
            }
        }
        // Maia's own look has it as it was.
        let own = Look::new(maia_theme::by_id("Day").colors());
        assert_eq!(sign_ink(&own, false), own.colors.faint);
    }

    #[test]
    fn no_line_stands_beside_the_tab_in_front_or_the_one_under_the_pointer() {
        let lines = |front, pointed| -> Vec<usize> {
            let all = 0..6;
            all.filter(|at| is_parted(*at, front, pointed)).collect()
        };
        assert_eq!(lines(0, None), [1, 2, 3, 4, 5], "after the last one too");
        assert_eq!(lines(2, None), [0, 3, 4, 5]);
        assert_eq!(lines(0, Some(3)), [1, 4, 5]);
        assert_eq!(lines(5, Some(5)), [0, 1, 2, 3]);
    }

    #[test]
    fn the_feet_of_the_tab_in_front_join_its_side_and_the_edge_of_the_panel() {
        for density in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let foot = Foot::new(Dots::new(density));
            let Foot { curve, line } = foot;
            assert!(curve.fract() == 0.0 && line.fract() == 0.0, "{foot:?}");
            for (is_right, side, panel) in [(false, curve, 0.0), (true, 0.0, curve + line)] {
                let [ground, along] = foot.outlines(is_right);
                let has = |points: &[[f32; 2]], x: f32, y: f32| {
                    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
                    points.iter().any(|at| near(at[0], x) && near(at[1], y))
                };
                // The side of the tab is the dots beside its edge, the line of the panel the last
                // ones above it.
                for x in [side, side + line] {
                    assert!(has(&along, x, 0.0), "{along:?}");
                }
                for y in [curve - line, curve] {
                    assert!(has(&along, panel, y), "{along:?}");
                    assert!(has(&ground, panel, y), "{ground:?}");
                }
            }
        }
    }

    #[test]
    fn tabs_shrink_together_until_they_scroll() {
        let one = Widths::new(1, 0, 900.0, OWN);
        assert_eq!((one.front, one.scroll), (OWN[1], false));
        for free in 2..40_u8 {
            let it = Widths::new(free.into(), 1, 900.0, OWN);
            assert!(it.front >= it.others && it.others >= OWN[0], "{it:?}");
            let others = f32::from(free - 1) * (it.others + GAP);
            let all = it.front + GAP + others + PINNED + GAP + BUTTON;
            assert_eq!(all > 900.5, it.scroll, "{free}: {it:?}");
        }
        assert!(Widths::new(40, 0, 900.0, OWN).scroll);
    }

    #[test]
    fn tabs_of_the_style_are_between_100_and_240_points_as_they_are_seen() {
        let look = Look {
            style: Style::Windows,
            ..Look::new(maia_theme::by_id(OF_WINDOWS.0).colors())
        };
        let seen = |free, room| {
            let it = Widths::new(free, 0, room, limits(&look));
            [it.front, it.others].map(|wide| (wide * look.style.scale()).round())
        };
        assert_eq!(seen(1, 900.0)[0], 240.0);
        assert_eq!(seen(40, 900.0), [100.0, 100.0]);
        // The only one with a name is not always the one in front: that may be pinned.
        let it = Widths::new(1, 1, 160.0, limits(&look));
        assert_eq!((it.others, it.scroll), (it.front, true));
        assert_eq!(limits(&Look::new(look.colors)), OWN);
    }

    #[test]
    fn the_tab_in_front_is_read_among_many() {
        let it = Widths::new(9, 0, 900.0, OWN);
        assert!(
            !it.scroll && it.front > 130.0 && it.others < ROOMY,
            "{it:?}"
        );
    }
}
