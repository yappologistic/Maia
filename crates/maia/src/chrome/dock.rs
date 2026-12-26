//! A tab that is carried: into another panel, or to the side of one, where it becomes a panel of
//! its own.

use maia_ui::{Look, icons, line, style};
use rune::{Drag, El, Phase, Picked, Tx};

use crate::app::App;
use crate::frame::Rect;
use crate::keys;
use crate::panel::Panel;
use crate::panels::{Edge, Id};

/// The share of a panel at each of its sides where a tab becomes a panel beside it.
const SIDE: f32 = 0.25;
/// Where the tab is drawn, from the pointer.
const BESIDE: [f32; 2] = [14.0, 10.0];
/// How large it is drawn.
const TILE: [f32; 2] = [176.0, 48.0];

/// Where a tab can be let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Among the tabs of this panel, before the one at this place; at the end without one.
    In(Id, Option<usize>),
    /// At this side of it.
    At(Id, Edge),
}

/// A tab on its way.
pub struct Docking {
    from: Id,
    tab: u64,
    /// Where the pointer is.
    at: [f32; 2],
    /// Where it would go, and the room it would have there.
    over: Option<(Spot, Rect)>,
    /// Whether the tab stays where it is, and another like it goes.
    copies: bool,
}

/// What a tab let go at `[x, y]` over a panel at `rect` does.
fn spot(id: Id, rect: Rect, [x, y]: [f32; 2]) -> (Spot, Rect) {
    let (across, down) = (
        (x - rect.x) / rect.w.max(1.0),
        (y - rect.y) / rect.h.max(1.0),
    );
    let sides = [
        (Edge::Left, across),
        (Edge::Right, 1.0 - across),
        (Edge::Top, down),
        (Edge::Bottom, 1.0 - down),
    ];
    let nearest = sides.into_iter().min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((edge, _)) = nearest.filter(|(_, share)| *share < SIDE) else {
        return (Spot::In(id, None), rect);
    };
    let (w, h) = (rect.w * 0.5, rect.h * 0.5);
    let part = match edge {
        Edge::Left => Rect { w, ..rect },
        Edge::Right => Rect {
            x: rect.x + w,
            w,
            ..rect
        },
        Edge::Top => Rect { h, ..rect },
        Edge::Bottom => Rect {
            y: rect.y + h,
            h,
            ..rect
        },
    };
    (Spot::At(id, edge), part)
}

/// The panel `found` belongs to, and its whole room.
fn panel_of(found: &[Picked]) -> Option<(Id, Rect)> {
    found.iter().find_map(|it| {
        let id = it.key()?.strip_prefix("panel/")?.parse().ok()?;
        let [x, y, w, h] = it.rect();
        Some((id, Rect { x, y, w, h }))
    })
}

fn strip_of(found: &[Picked]) -> Option<Id> {
    let mut keys = found.iter().filter_map(Picked::key);
    keys.find_map(|key| key.strip_prefix("strip/")?.parse().ok())
}

/// Where in the strip of `panel` a tab let go at `x` goes, and the line that shows it.
fn slot(panel: &Panel, found: &[Picked], x: f32) -> (Spot, Rect) {
    let tab = found.iter().find_map(|it| {
        let id: u64 = it.key()?.strip_prefix("tab/")?.parse().ok()?;
        let at = panel.tabs().iter().position(|tab| tab.id == id)?;
        Some((at, it.rect()))
    });
    let Some((at, [left, y, w, h])) = tab else {
        return (Spot::In(panel.id, None), Rect::default());
    };
    let after = x > left + w * 0.5;
    let line = Rect {
        x: if after { left + w } else { left },
        y,
        w: 0.0,
        h,
    };
    (Spot::In(panel.id, Some(at + usize::from(after))), line)
}

impl App {
    /// Follows the tab `tab` of the panel `from` that the pointer carries.
    pub(super) fn dock_drag(&mut self, from: Id, tab: u64, drag: &Drag, tx: &mut Tx) {
        match drag.phase {
            Phase::Down => self.underway.docking = None,
            Phase::Move => {
                let at = drag.window_point();
                let copies = keys::dragging(tx.mods()).0;
                tx.elements_at(at[0], at[1], move |app: &mut Self, found, _| {
                    let over = match strip_of(&found) {
                        // Among its own neighbours it only changes places with them.
                        Some(id) if id == from && !copies => return app.underway.docking = None,
                        Some(id) => app.panels.get(id).map(|panel| slot(panel, &found, at[0])),
                        None => panel_of(&found).map(|(id, rect)| spot(id, rect, at)),
                    };
                    let over = over.filter(|(spot, _)| app.can_dock(from, *spot, copies));
                    // The button may be up already.
                    if app.underway.docking.is_some() || drag_began(app, from, tab) {
                        app.underway.docking = Some(Docking {
                            from,
                            tab,
                            at,
                            over,
                            copies,
                        });
                    }
                });
                tx.instant();
            }
            Phase::Up => {
                let Some(docking) = self.underway.docking.take() else {
                    return;
                };
                if !drag.cancelled()
                    && let Some((spot, _)) = docking.over
                {
                    self.dock(docking.from, docking.tab, spot, docking.copies);
                }
            }
        }
    }

    fn can_dock(&self, from: Id, spot: Spot, copies: bool) -> bool {
        let alone = self.panels.get(from).is_none_or(|it| it.tabs().len() < 2);
        match spot {
            Spot::In(id, _) => id != from || copies,
            // The only tab of a panel at its own side would be where it is.
            Spot::At(id, _) => id != from || copies || !alone,
        }
    }

    /// Takes the tab `tab` of the panel `from` to `spot`, or one like it when it `copies`.
    pub fn dock(&mut self, from: Id, tab: u64, spot: Spot, copies: bool) {
        let place = |panel: &Panel| panel.tabs().iter().position(|it| it.id == tab);
        let Some(at) = self.panels.get(from).and_then(place) else {
            return;
        };
        if copies {
            let tabs = self.panels.get(from).map(Panel::tabs);
            let Some(tab) = tabs.and_then(|tabs| tabs.get(at)) else {
                return;
            };
            let (moment, pinned) = (tab.moment(), tab.pinned);
            match spot {
                Spot::In(id, to) => {
                    self.new_tab(id, moment, true);
                    if let Some(panel) = self.panels.get_mut(id) {
                        if pinned {
                            panel.pin(panel.front());
                        }
                        panel.shift(panel.front(), to.unwrap_or(usize::MAX));
                        self.panels.focus(id);
                    }
                }
                Spot::At(id, edge) => self.split(id, moment, edge),
            }
            return self.rewatch();
        }
        let taken = self.panels.get_mut(from).and_then(|panel| panel.take(at));
        // The last tab of a panel takes the panel with it.
        let taken = taken.or_else(|| self.panels.close(from).and_then(Panel::into_tab));
        let Some(tab) = taken else { return };
        match spot {
            Spot::In(id, to) => {
                if let Some(panel) = self.panels.get_mut(id) {
                    panel.insert(tab, Some(to.unwrap_or(usize::MAX)), true);
                    self.panels.focus(id);
                }
            }
            Spot::At(id, edge) => {
                let number = self.number();
                self.panels.split(id, Panel::new(number, tab), edge);
            }
        }
        self.rewatch();
    }
}

/// Whether the tab is still one that can be carried.
fn drag_began(app: &App, from: Id, tab: u64) -> bool {
    app.panels
        .get(from)
        .is_some_and(|panel| panel.tabs().iter().any(|it| it.id == tab))
}

/// The tab that is carried, and the room it would have.
pub fn docking(app: &App, (wide, high): (f32, f32)) -> Option<El> {
    let docking = app.underway.docking.as_ref()?;
    let tabs = app.panels.get(docking.from)?.tabs();
    let tab = tabs.iter().find(|it| it.id == docking.tab)?;
    let room = docking.over.and_then(|(_, rect)| room(&app.look, rect));
    // Within the window, also where it ends.
    let x = (docking.at[0] + BESIDE[0]).min(wide - TILE[0] - 8.0);
    let y = (docking.at[1] + BESIDE[1]).min(high - TILE[1] - 8.0);
    let tile = tile(&app.look, app.title_of(tab), docking.does());
    Some(
        rune::el()
            .key("dock")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .a11y_hidden()
            .children(room)
            .child(tile.pin(Some(x.max(0.0)), Some(y.max(0.0)), None, None)),
    )
}

impl Docking {
    /// What letting go does.
    fn does(&self) -> Option<&'static str> {
        self.over.map(|(spot, _)| match (spot, self.copies) {
            (Spot::In(..), false) => "Move into this panel",
            (Spot::In(..), true) => "Copy into this panel",
            (Spot::At(..), false) => "Move to a new panel",
            (Spot::At(..), true) => "Copy to a new panel",
        })
    }
}

/// The part of a panel that the tab would have. Between two tabs there is room for a line.
fn room(look: &Look, Rect { x, y, w, h }: Rect) -> Option<El> {
    let accent = look.colors.accent;
    if w > 0.0 {
        let room = rune::el()
            .key("dock/room")
            .pin(Some(x + 4.0), Some(y + 4.0), None, None)
            .size(w - 8.0, h - 8.0)
            .radius(look.corner(style::SHEET - 4.0))
            .fill(accent.alpha(0.12))
            .border(1.5, accent);
        return Some(room);
    }
    (h > 0.0).then(|| {
        rune::el()
            .key("dock/slot")
            .pin(Some(x - 1.0), Some(y + 3.0), None, None)
            .size(2.0, h - 6.0)
            .radius(1.0)
            .fill(accent)
    })
}

/// What the pointer carries.
fn tile(look: &Look, title: String, does: Option<&'static str>) -> El {
    let c = &look.colors;
    let title = line(title, style::LABEL, c.ink)
        .truncate()
        .shrink()
        .min_w(0.0);
    let name = rune::row()
        .gap(8.0)
        .items_center()
        .child(rune::icon(&icons::FOLDER, 15.0).color(c.accent_text))
        .child(title);
    rune::col()
        .w(TILE[0])
        .px(10.0)
        .py(6.0)
        .gap(1.0)
        .radius(look.corner(style::CONTROL + 2.0))
        .fill(c.raised)
        .border(1.0, c.line)
        .shadow(4.0, 14.0, c.shadow)
        .child(name)
        .children(does.map(|does| line(does, style::META, c.accent_text)))
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Shows the tab in front carried to the right side of its panel at `rect`.
    pub fn show_docking(&mut self, rect: Rect) {
        let at = [rect.x + rect.w * 0.85, rect.y + rect.h * 0.4];
        self.underway.docking = Some(Docking {
            from: self.panels.active(),
            tab: self.tab().id,
            at,
            over: Some(spot(self.panels.active(), rect, at)),
            copies: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sides_split_and_the_middle_joins() {
        let rect = Rect {
            x: 100.0,
            y: 50.0,
            w: 400.0,
            h: 200.0,
        };
        assert_eq!(spot(7, rect, [300.0, 150.0]), (Spot::In(7, None), rect));
        let (at, part) = spot(7, rect, [480.0, 140.0]);
        assert_eq!(at, Spot::At(7, Edge::Right));
        assert_eq!((part.x, part.w, part.h), (300.0, 200.0, 200.0));
        assert_eq!(spot(7, rect, [300.0, 55.0]).0, Spot::At(7, Edge::Top));
    }
}
