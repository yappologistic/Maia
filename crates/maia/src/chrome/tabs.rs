//! The tabs of a panel.

use maia_config::Command;
use maia_ui::{IconButton, Look, icons, line, spinner, style};
use rune::{Color, Drag, El, Phase, Tx};

use crate::app::App;
use crate::files;
use crate::frame::Rect;
use crate::keys;
use crate::panel::Panel;
use crate::tab::Tab;

/// The width of a tab where there is room, the least it is drawn at, and that of a pinned one.
const WIDE: f32 = 190.0;
const LEAST: f32 = 72.0;
const PINNED: f32 = 38.0;
const HIGH: f32 = 30.0;
/// The most a tab in front is high in the manner of Windows, where it reaches down to its panel,
/// and what the others and the buttons beside them stay above that.
const JOINED: f32 = 35.0;
const ABOVE: f32 = 3.0;
/// Between two tabs, and a button after them with the room before it.
const GAP: f32 = 2.0;
const BUTTON: f32 = 32.0;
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
}

impl Widths {
    /// Those of `free` tabs that are not pinned beside `pins` that are, in `room` points.
    fn new(free: usize, pins: usize, room: f32) -> Self {
        let (free, pins) = (free.max(1) as f32, pins as f32);
        let room = room - BUTTON - pins * (PINNED + GAP) - free * GAP;
        let each = (room / free).min(WIDE);
        if each >= ROOMY || free < 2.0 {
            return Self {
                front: each.max(LEAST),
                others: each,
                scroll: each < LEAST,
            };
        }
        let others = free - 1.0;
        let spare = room - LEAST * others;
        let front = (room * FRONT).min(READ).min(spare).max(each).max(LEAST);
        let each = (room - front) / others;
        Self {
            front,
            others: each.max(LEAST),
            scroll: each < LEAST - 0.1,
        }
    }

    fn of(self, panel: &Panel, at: usize) -> f32 {
        match panel.tabs().get(at) {
            Some(tab) if tab.pinned => PINNED,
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
    // One that stands on its panel leaves the round corner of that free.
    let look = &app.look;
    let before = if look.is_windows() {
        look.corner(style::SHEET)
    } else {
        0.0
    };
    rune::row()
        .key(format!("strip/{}", panel.id))
        .pin(Some(rect.x), Some(rect.y), None, None)
        .h(rect.h)
        .max_w(rect.w)
        .pl(before)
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
        .child(strip(app, panel, rect.w - before))
}

/// The tabs of `panel` in `room` points, the button for another, and one for the list of all
/// tabs where not all of them are to be seen.
fn strip(app: &App, panel: &Panel, room: f32) -> El {
    let look = &app.look;
    let count = panel.tabs().len();
    let pins = panel.tabs().iter().filter(|tab| tab.pinned).count();
    let held = panel.held.filter(|held| count < held.count);
    let widths = held.map_or_else(|| Widths::new(count - pins, pins, room), |held| held.widths);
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
    let is_windows = look.is_windows();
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
        (list.h_full().items_end(), whole.h_full().items_end())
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
    /// Whether the one after it is.
    before_front: bool,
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
        rune::icon(app.icon_of(tab), 14.0).color(sign_ink(look, self.is_front))
    }

    /// Its title, and the folder it is in where another has the same.
    fn name(&self, title: String) -> El {
        let c = &self.app.look.colors;
        let ink = if self.is_front { c.ink } else { c.quiet };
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
            .child(line(title, self.app.look.label(), ink).shrink().min_w(0.0))
            .children(within)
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
            body.fill(c.sheet)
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
        if self.is_front {
            let corner = look.corner(style::TAB);
            return body
                .h(JOINED)
                .corners([corner, corner, 0.0, 0.0])
                .fill(c.sheet)
                .border_sides([1.0, 1.0, 0.0, 1.0], c.line);
        }
        let part = (!self.before_front).then(|| {
            rune::el()
                .pin(None, Some((HIGH - 14.0) / 2.0), Some(-1.5), None)
                .size(look.hair(), 14.0)
                .fill(c.line)
                .inert()
        });
        body.mb(ABOVE).hover_fill(c.hover).children(part)
    }
}

/// The tab at `at` in `panel`, and what the pointer does with it.
fn tab(app: &App, panel: &Panel, at: usize, widths: Widths) -> El {
    let Some(tab) = panel.tabs().get(at) else {
        return rune::el();
    };
    let (id, tab_id) = (panel.id, tab.id);
    let shown = Shown {
        app,
        panel,
        tab,
        is_front: panel.front() == at,
        before_front: panel.front() == at + 1,
        width: widths.of(panel, at),
    };
    let held = Held {
        widths,
        count: panel.tabs().len(),
    };
    let shut = move |app: &mut App, _: &mut Tx| {
        app.shut_tab(id, tab_id);
        if let Some(panel) = app.panels.get_mut(id) {
            panel.held = Some(held);
        }
    };
    let has_cross = !tab.pinned && (shown.is_front || shown.width >= ROOMY);
    let close = has_cross.then(|| {
        let key = format!("close-tab/{tab_id}");
        IconButton::new(&app.look, key, &icons::WINDOW_CLOSE, "Close tab")
            .size(24.0)
            .on_press(shut)
            .el()
            .group_opacity(if shown.is_front { 0.7 } else { 0.0 }, 1.0)
    });
    shown
        .body(close)
        .press_on_down()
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
    fn tabs_shrink_together_until_they_scroll() {
        let one = Widths::new(1, 0, 900.0);
        assert_eq!((one.front, one.scroll), (WIDE, false));
        for free in 2..40_u8 {
            let it = Widths::new(free.into(), 1, 900.0);
            assert!(it.front >= it.others && it.others >= LEAST, "{it:?}");
            let others = f32::from(free - 1) * (it.others + GAP);
            let all = it.front + GAP + others + PINNED + GAP + BUTTON;
            assert_eq!(all > 900.5, it.scroll, "{free}: {it:?}");
        }
        assert!(Widths::new(40, 0, 900.0).scroll);
    }

    #[test]
    fn the_tab_in_front_is_read_among_many() {
        let it = Widths::new(9, 0, 900.0);
        assert!(
            !it.scroll && it.front > 130.0 && it.others < ROOMY,
            "{it:?}"
        );
    }
}
