//! The inspector around its preview: where it is in the panel, its name, its line of buttons.

use maia_base::names::shown;
use maia_base::say;
use maia_config::Command;
use maia_config::settings::InspectorLayout;
use maia_fs::kind::Kind;
use maia_ui::{IconButton, Item, Look, empty, hairline, icons, line, spinner, style};
use rune::{El, PointerEvent, Tx, WheelEvent};

use super::facts::{EDGE, facts};
use super::options::USUAL;
use super::show::{Place, Show};
use super::subject::Subject;
use super::turn::{Inspector, Now};
use crate::app::App;
use crate::beside::{Beside, Line};
use crate::frame::Rect;
use crate::keys;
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

/// The inspector of `panel` when it is open, beside its list or below it in `room` for both, or
/// alone where that is too small for two.
pub fn beside(app: &App, panel: &Panel, room: Rect) -> Option<Result<Beside, El>> {
    let id = panel.id;
    let inspector = app.inspect.of(id).filter(|_| panel.inspector)?;
    let options = &app.inspect.options;
    let wanted = options.place.unwrap_or(app.settings.inspector_layout);
    let Some(split) = split([room.w, room.h], wanted, options.share()) else {
        return Some(Err(view(app, id, inspector, [room.w, room.h])));
    };
    let (list, size) = if split.beside {
        ([split.list, room.h], [split.inspector, room.h])
    } else {
        ([room.w, split.list], [room.w, split.inspector])
    };
    let line = Line {
        key: format!("inspector/{id}/line"),
        at: split.list,
        beside: split.beside,
        share: |app| app.inspect.options.share(),
        give: |app, share| {
            let options = &mut app.inspect.options;
            options.set_share(share.unwrap_or(USUAL));
        },
    };
    Some(Ok(Beside {
        el: view(app, id, inspector, size),
        list,
        line,
    }))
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
            let is_in = (0.0..at.w).contains(&at.x) && (0.0..at.h).contains(&at.y);
            app.pressed_at_preview(id, is_in);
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
    // What is over the window is not beside the list as well.
    let now = inspector.now.as_ref();
    let now = now.filter(|_| slow.is_none() && !app.is_quick(id));
    let Some((now, show)) = now.and_then(|now| Some((now, now.show.as_deref()?))) else {
        let ring = slow.map(|_| spinner(look, 20.0, c.faint));
        return body.child(rune::col().size(room[0], room[1]).center().children(ring));
    };
    let room = [room[0], (room[1] - foot_high(&app.look) - 1.0).max(0.0)];
    let at = Place {
        panel: id,
        serial: now.serial,
        size: room,
    };
    body.child(main(app, now, show, at))
        .child(hairline(look))
        .child(bar_of(app, now.subject.kind, show, at))
}

/// The preview, and what is known about the file beside it or below it.
fn main(app: &App, now: &Now, show: &dyn Show, at: Place) -> El {
    let room = at.size;
    let sized = |size: [f32; 2]| Place { size, ..at };
    let shown = |size: [f32; 2]| enlarging(show, app, sized(size));
    let has_facts = app.saved.shows_facts(now.subject.kind);
    // The facts take what they need, and leave the preview the larger part.
    if has_facts && room[0] > FACTS_BESIDE {
        let left = room[0] - FACTS - 1.0;
        let (known, high) = facts(app, now, sized([FACTS, room[1]]));
        rune::row()
            .size(room[0], room[1])
            .child(shown([left, room[1]]))
            .child(
                rune::el()
                    .size(app.look.hair(), room[1])
                    .fill(app.look.colors.line),
            )
            .child(rune::col().size(FACTS, room[1]).child(known.h(high)))
    } else if has_facts && room[1] > 230.0 {
        let (known, high) = facts(app, now, sized([room[0], room[1] * 0.44]));
        rune::col()
            .size(room[0], room[1])
            .child(shown([room[0], room[1] - high - 1.0]))
            .child(hairline(&app.look))
            .child(known)
    } else {
        shown(room)
    }
}

/// The preview in its place. Ctrl and the wheel make its text larger and smaller.
pub(super) fn enlarging(show: &dyn Show, app: &App, at: Place) -> El {
    let has_letters = show.has_letters();
    rune::el()
        .key(at.key("body"))
        .size(at.size[0], at.size[1])
        .on_wheel(move |app: &mut App, wheel: WheelEvent, tx: &mut Tx| {
            let sizes = has_letters && wheel.mods.cmd;
            if sizes {
                let wheel = app.wheel_way(wheel);
                let options = &mut app.inspect.options;
                let by = options.notches.take(&wheel);
                options.enlarge(Some(by));
                tx.instant();
            }
            sizes
        })
        .child(show.view(app, at))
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
        .child(line(shown(&subject.name), style::LABEL, c.ink).truncate())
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
        // Where there is little room the name has it.
        .children(has_room.then(|| subject.sign(app, 28.0).mr(10.0)))
        .child(words)
        .children(edit)
        .children(find)
        .child(more)
        .child(button(Command::ToggleInspector, &icons::X, "Close preview"))
}

/// How high the line below a preview is: in the style of macOS as high as the one with the count
/// below the list beside it, the hairline above it among that.
fn foot_high(look: &Look) -> f32 {
    if look.is_mac() { 27.0 } else { style::FOOT }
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
        .size(at.size[0], foot_high(look))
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
    /// The mouse was pressed in the preview of the panel `id`, which has the keyboard then, or
    /// somewhere else.
    fn pressed_at_preview(&mut self, id: Id, is_in: bool) {
        // What lies over the window is not beside a list.
        if self.over.popup.is_some() || self.over.dialog.is_some() {
            return;
        }
        if is_in {
            self.panels.focus(id);
            self.inspect.focus = Some(id);
        } else if self.inspect.focus == Some(id) {
            self.inspect.focus = None;
        }
    }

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
                .signed(&icons::INFO)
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
