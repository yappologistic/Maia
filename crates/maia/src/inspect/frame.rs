//! The inspector around its preview: where it is in the panel, its name, its line of buttons.

use maia_base::say;
use maia_config::Command;
use maia_config::settings::InspectorLayout;
use maia_fs::kind::Kind;
use maia_ui::{IconButton, Item, empty, hairline, icons, line, spinner, style};
use rune::{Cursor, Drag, El, Phase, PointerEvent, Tx, WheelEvent};

use super::facts::{EDGE, facts};
use super::show::{Place, Show};
use super::subject::Subject;
use super::turn::Inspector;
use crate::app::App;
use crate::chrome;
use crate::frame::Rect;
use crate::keys;
use crate::list;
use crate::panel::Panel;
use crate::panels::Id;
use crate::popup::Lines;

/// The height of the name above a preview.
const HEAD: f32 = 46.0;
/// The least width of a list and of an inspector that are beside each other.
const LEAST_WIDE: f32 = 180.0;
/// The least height of a list, and of an inspector below it, which has its name and its foot.
const LEAST_HIGH: [f32; 2] = [96.0, 170.0];
/// How wide the facts are beside a preview, and from which width on they are there.
const FACTS: f32 = 300.0;
const FACTS_BESIDE: f32 = 620.0;
/// What there is of the line between them to take hold of.
const HOLD: f32 = 9.0;

/// Where a list and its inspector are in a panel.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Split {
    /// Whether they are beside each other.
    beside: bool,
    /// How wide or how high the list is with what belongs to it.
    list: f32,
    /// The same of the inspector.
    inspector: f32,
}

/// Divides `room`. Nothing where there is too little for both: the inspector then has all of it,
/// until it is closed.
fn split(room: [f32; 2], wanted: InspectorLayout, share: f32) -> Option<Split> {
    let beside = match wanted {
        InspectorLayout::Right => true,
        InspectorLayout::Bottom => false,
        InspectorLayout::Auto => room[0] > room[1] * 1.15,
    };
    let (long, [list, inspector]) = if beside {
        (room[0], [LEAST_WIDE; 2])
    } else {
        (room[1], LEAST_HIGH)
    };
    if long < list + inspector {
        return None;
    }
    let inspector = (long * share).clamp(inspector, long - list).round();
    Some(Split {
        beside,
        list: long - inspector,
        inspector,
    })
}

/// The list of `panel` with its foot, and its inspector when that is open. `rect` is the whole
/// panel, and `top` how far down in it they begin.
pub fn around(app: &App, panel: &Panel, rect: Rect, top: f32) -> El {
    let room = [rect.w, (rect.h - top).max(0.0)];
    let with_foot = |size: [f32; 2]| {
        let room = [size[0], (size[1] - style::FOOT).max(0.0)];
        let (readme, high) = super::readme::card(app, panel, room).unzip();
        let list = [room[0], room[1] - high.unwrap_or(0.0)];
        rune::col()
            .size(size[0], size[1])
            .child(list::list(app, panel, list))
            .children(readme)
            .child(chrome::foot(app, panel, size[0]))
    };
    let Some(inspector) = app.inspect.of(panel.id).filter(|_| panel.inspector) else {
        return with_foot(room);
    };
    let options = &app.inspect.options;
    let wanted = options.place.unwrap_or(app.settings.inspector_layout);
    let Some(split) = split(room, wanted, options.share()) else {
        return view(app, panel.id, inspector, room);
    };
    let size = if split.beside {
        [split.inspector, room[1]]
    } else {
        [room[0], split.inspector]
    };
    let shown = view(app, panel.id, inspector, size);
    let line = divider(app, panel.id, rect, top, split);
    if split.beside {
        rune::row()
            .size(room[0], room[1])
            .child(with_foot([split.list, room[1]]))
            .child(shown)
            .child(line)
    } else {
        rune::col()
            .size(room[0], room[1])
            .child(with_foot([room[0], split.list]))
            .child(shown)
            .child(line)
    }
}

/// The line between a list and its inspector, which can be dragged.
fn divider(app: &App, id: Id, rect: Rect, top: f32, split: Split) -> El {
    let c = &app.look.colors;
    let beside = split.beside;
    let high = rect.h - top;
    let (start, long) = if beside {
        (rect.x, rect.w)
    } else {
        (rect.y + top, high)
    };
    let hold = if beside {
        rune::row()
            .pin(Some(split.list - HOLD / 2.0), Some(0.0), None, None)
            .size(HOLD, high)
            .cursor(Cursor::ResizeColumn)
    } else {
        rune::row()
            .pin(Some(0.0), Some(split.list - HOLD / 2.0), None, None)
            .size(rect.w, HOLD)
            .cursor(Cursor::ResizeRow)
    };
    let ground = rune::el().fill(c.line);
    let lit = rune::el()
        .radius(1.0)
        .fill(c.accent)
        .group_opacity(0.0, 1.0);
    let laid = |el: El, thick: f32| {
        let at = Some((HOLD - thick) / 2.0);
        if beside {
            el.pin(at, Some(0.0), None, None).size(thick, high)
        } else {
            el.pin(Some(0.0), at, None, None).size(rect.w, thick)
        }
    };
    hold.key(format!("inspector/{id}/line"))
        .hover_group()
        .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            let options = &mut app.inspect.options;
            match drag.phase {
                Phase::Down => drag.data = options.share(),
                _ if drag.cancelled() => options.set_share(drag.data),
                Phase::Move => {
                    let [x, y] = drag.window_point();
                    let at = if beside { x } else { y };
                    options.set_share(1.0 - (at - start) / long.max(1.0));
                    tx.instant();
                }
                Phase::Up => {}
            }
        })
        .child(laid(ground, 1.0))
        .child(laid(lit, 3.0))
}

fn view(app: &App, id: Id, inspector: &Inspector, size: [f32; 2]) -> El {
    let look = &app.look;
    let c = &look.colors;
    let slow = inspector.coming.as_ref().filter(|coming| coming.is_late);
    let subject = match (slow, &inspector.now) {
        (Some(coming), _) => Some(&coming.subject),
        (None, Some(now)) => Some(&now.subject),
        (None, None) => inspector.coming.as_ref().map(|coming| &coming.subject),
    };
    let body = rune::col()
        .key(format!("inspector/{id}"))
        .role("region")
        .label("Preview")
        .size(size[0], size[1])
        .fill(c.sheet)
        .clip_soft(0.0)
        .on_any_press(move |app: &mut App, _, at: PointerEvent, _: &mut Tx| {
            // What lies over the window is not beside a list.
            if app.popup.is_some() || app.dialog.is_some() {
                return;
            }
            let is_in = (0.0..at.w).contains(&at.x) && (0.0..at.h).contains(&at.y);
            if is_in {
                app.panels.focus(id);
                app.inspect.focus = Some(id);
            } else if app.inspect.focus == Some(id) {
                app.inspect.focus = None;
            }
        });
    let Some(subject) = subject else {
        let why = "What the keyboard is at in the list is shown here.";
        let room = rune::col().size(size[0], size[1]);
        return body.child(room.child(empty(look, &icons::EYE, "Nothing to preview", why, None)));
    };
    let body = body
        .child(head(app, id, subject, slow.is_none(), size[0]))
        .child(hairline(look));
    let room = [size[0], (size[1] - HEAD - 1.0).max(0.0)];
    let now = inspector.now.as_ref().filter(|_| slow.is_none());
    let Some((now, show)) = now.and_then(|now| Some((now, now.show.as_deref()?))) else {
        let ring = slow.map(|_| spinner(look, 20.0, c.faint));
        return body.child(rune::col().size(room[0], room[1]).center().children(ring));
    };
    let room = [room[0], (room[1] - style::FOOT - 1.0).max(0.0)];
    let at = Place {
        panel: id,
        serial: now.serial,
        size: room,
    };
    let sized = |size: [f32; 2]| Place { size, ..at };
    let has_facts = app.saved.shows_facts(now.subject.kind);
    let has_letters = show.has_letters();
    let picture = |size: [f32; 2]| {
        rune::el()
            .key(at.key("body"))
            .size(size[0], size[1])
            .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
                let sizes = has_letters && wheel.mods.ctrl;
                if sizes {
                    let wheel = app.wheel_way(wheel);
                    let options = &mut app.inspect.options;
                    let by = options.notches.take(&wheel);
                    options.enlarge(Some(by));
                    tx.instant();
                }
                sizes
            })
            .child(show.view(app, sized(size)))
    };
    // The facts take what they need, and leave the preview the larger part.
    let main = if has_facts && room[0] > FACTS_BESIDE {
        let left = room[0] - FACTS - 1.0;
        let (known, high) = facts(app, now, sized([FACTS, room[1]]));
        rune::row()
            .size(room[0], room[1])
            .child(picture([left, room[1]]))
            .child(rune::el().size(1.0, room[1]).fill(c.line))
            .child(rune::col().size(FACTS, room[1]).child(known.h(high)))
    } else if has_facts && room[1] > 230.0 {
        let (known, high) = facts(app, now, sized([room[0], room[1] * 0.44]));
        rune::col()
            .size(room[0], room[1])
            .child(picture([room[0], room[1] - high - 1.0]))
            .child(hairline(look))
            .child(known)
    } else {
        picture(room)
    };
    body.child(main)
        .child(hairline(look))
        .child(bar_of(app, now.subject.kind, show, sized(room)))
}

/// The name of the file, what it is, and what can be done with all of them.
fn head(app: &App, id: Id, subject: &Subject, is_there: bool, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let mut about = subject.what.clone();
    let holds = || Some(app.engines.totals.get(&subject.path)?.size);
    let size = if subject.folder {
        holds()
    } else {
        subject.size
    };
    if let Some(size) = size.filter(|_| subject.special.is_none()) {
        about = format!("{about} · {}", say::size(size));
    }
    let words = rune::col()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .child(line(subject.name.clone(), style::LABEL, c.ink).truncate())
        .child(line(about, style::META, c.quiet).truncate());
    let button = |command: Command, icon, label: &str| {
        let is_on = app.is_on(command);
        let button = IconButton::new(look, format!("inspector/{id}/{label}"), icon, label)
            .keys(keys::caps(&app.keymap, command))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.panels.focus(id);
                app.run(command, tx);
            });
        match is_on.filter(|_| command != Command::ToggleInspector) {
            Some(on) => button.on(on).el(),
            None => button.el(),
        }
    };
    let show = app.inspect.show(id).filter(|_| is_there);
    let can = |command| show.is_some_and(|show: &dyn Show| show.can(command));
    let has_room = wide > 250.0;
    let find = (has_room && can(Command::FindInPreview))
        .then(|| button(Command::FindInPreview, &icons::SEARCH, "Find"));
    let is_small = subject
        .size
        .is_some_and(|size| size <= maia_text::edit::LARGEST);
    let edits = subject.real && is_small && can(Command::EditInPreview);
    let edit =
        (has_room && edits).then(|| button(Command::EditInPreview, &icons::PENCIL, "Edit here"));
    let more = IconButton::new(
        look,
        format!("inspector/{id}/more"),
        &icons::ELLIPSIS,
        "Preview options",
    )
    .on_press(move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.preview_menu(id, tx);
    })
    .el();
    rune::row()
        .size(wide, HEAD)
        .pl(EDGE)
        .pr(8.0)
        .gap(2.0)
        .items_center()
        .child(subject.sign(app, 28.0).mr(10.0))
        .child(words)
        .children(edit)
        .children(find)
        .child(more)
        .child(button(Command::ToggleInspector, &icons::X, "Close preview"))
}

/// The line below a preview: what it says of itself, and the button for the facts.
fn bar_of(app: &App, kind: Kind, show: &dyn Show, at: Place) -> El {
    let look = &app.look;
    let about = IconButton::new(look, at.key("about"), &icons::INFO, "Details")
        .size(24.0)
        .on(app.saved.shows_facts(kind))
        .on_press(move |app: &mut App, _: &mut Tx| app.toggle_facts(kind))
        .el();
    rune::row()
        .size(at.size[0], style::FOOT)
        .pl(EDGE)
        .pr(8.0)
        .gap(2.0)
        .items_center()
        .child(
            rune::row()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .h_full()
                .gap(2.0)
                .items_center()
                .children(show.bar(app, at)),
        )
        .child(about)
}

impl App {
    /// Opens or closes the facts, for this kind of file from now on.
    fn toggle_facts(&mut self, kind: Kind) {
        let shows = !self.saved.shows_facts(kind);
        self.saved.facts.insert(kind, shows);
        self.keep_saved();
    }

    /// The menu of the preview in the panel `id`.
    pub(super) fn preview_menu(&mut self, id: Id, tx: &mut Tx) {
        let mut lines = Lines::new();
        if let Some(show) = self.inspect.show(id) {
            show.menu(self, id, &mut lines);
        }
        lines.rule();
        if let Some(kind) = self.inspect.now(id).map(|now| now.subject.kind) {
            let details = Item::act("Details")
                .signed(Some(&icons::INFO))
                .turned(self.saved.shows_facts(kind));
            lines.line(details, move |app, _| app.toggle_facts(kind));
        }
        let options = &self.inspect.options;
        lines.rule().head("Preview at");
        for (label, icon, place) in [
            ("The Better Side", None, InspectorLayout::Auto),
            ("Right", Some(&icons::PANEL_RIGHT), InspectorLayout::Right),
            (
                "Bottom",
                Some(&icons::PANEL_BOTTOM),
                InspectorLayout::Bottom,
            ),
        ] {
            let now = options.place.unwrap_or(self.settings.inspector_layout);
            let item = Item::act(label).turned(now == place).signed(icon);
            lines.line(item, move |app, tx| {
                app.inspect.options.place = Some(place);
                tx.instant();
            });
        }
        self.open_menu(lines, None, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inspector_is_where_there_is_more_room() {
        let beside = |room, wanted| split(room, wanted, 0.42).unwrap().beside;
        let auto = |room| beside(room, InspectorLayout::Auto);
        assert!(auto([900.0, 600.0]) && !auto([600.0, 600.0]));
        assert!(!beside([900.0, 600.0], InspectorLayout::Bottom));
        assert!(beside([400.0, 600.0], InspectorLayout::Right));
    }

    #[test]
    fn neither_side_is_pushed_out() {
        let at = split([1000.0, 500.0], InspectorLayout::Right, 0.42).unwrap();
        assert_eq!((at.list, at.inspector), (580.0, 420.0));
        let at = split([400.0, 300.0], InspectorLayout::Right, 0.85).unwrap();
        assert_eq!((at.list, at.inspector), (180.0, 220.0));
        let at = split([400.0, 300.0], InspectorLayout::Bottom, 0.15).unwrap();
        assert_eq!((at.list, at.inspector), (130.0, 170.0));
        assert_eq!(split([400.0, 250.0], InspectorLayout::Bottom, 0.5), None);
        assert_eq!(split([200.0, 600.0], InspectorLayout::Right, 0.5), None);
    }
}
