//! The command bar of a panel in the manner of Windows: what can be done to files, below the
//! path. All of it are commands that the menus and the keys have too.

use maia_config::Command;
use maia_ui::{IconButton, icons, line, style};
use rune::{El, Icon, Tx};

use crate::app::App;
use crate::frame::Rect;
use crate::keys;
use crate::palette::sign;
use crate::panel::Panel;
use crate::panels::Id;

/// How high it is without the line below it, and how high the bar of the path is over it. The two
/// are one head.
const HIGH: f32 = 37.0;
/// A bar as wide as this has words beside the signs of what opens a menu.
const WORDS: f32 = 480.0;
/// A narrower one has no room for all its signs, and is not there: the menu has all of it.
const LEAST: f32 = 316.0;
/// The same for how high the panel is.
const LEAST_HIGH: f32 = 260.0;
/// What is done to files, in the order of the bar.
const DEEDS: [Command; 5] = [
    Command::Cut,
    Command::Copy,
    Command::Paste,
    Command::Rename,
    Command::Trash,
];

/// Whether `panel` at `rect` has the bar. Not where it is not wanted, where a page is in place of
/// the list, and where there is no room.
pub fn has_commands(app: &App, panel: &Panel, rect: Rect) -> bool {
    let is_wanted = app.look.is_windows() && app.settings.command_bar;
    let is_list = !panel.tab().hides_list();
    is_wanted && is_list && rect.w >= LEAST && rect.h >= LEAST_HIGH
}

/// How high the bar of the path of `panel` at `rect` is, without the line below the head.
pub fn tools_high(app: &App, panel: &Panel, rect: Rect) -> f32 {
    if has_commands(app, panel, rect) {
        HIGH
    } else {
        style::TOOLS
    }
}

/// How much the head of `panel` at `rect` takes from it: the path, the bar where it is there, and
/// the line below them.
pub fn head_high(app: &App, panel: &Panel, rect: Rect) -> f32 {
    let commands = if has_commands(app, panel, rect) {
        HIGH
    } else {
        0.0
    };
    tools_high(app, panel, rect) + commands + 1.0
}

/// The bar, where [`has_commands`] says so.
pub fn commands(app: &App, panel: &Panel, rect: Rect) -> Option<El> {
    if !has_commands(app, panel, rect) {
        return None;
    }
    let (look, id) = (&app.look, panel.id);
    let c = &look.colors;
    let is_wide = rect.w >= WORDS;
    let part = || rune::el().size(look.hair(), 18.0).mx(5.0).fill(c.line);
    let new = Opener {
        key: "new",
        icon: &icons::PLUS,
        name: "New",
        works: can(app, id, Command::NewFolder) || can(app, id, Command::NewFile),
        open: App::new_menu,
    };
    let sort = Opener {
        key: "sort",
        icon: &icons::ARROW_DOWN_A_Z,
        name: "Sort",
        works: true,
        open: App::sort_menu,
    };
    let view = Opener {
        key: "view",
        icon: super::tools::mode_icon(panel.tab().mode()),
        name: "View",
        works: true,
        open: App::view_menu,
    };
    let bar = rune::row()
        .key(format!("commands/{id}"))
        .size(rect.w, HIGH)
        .px(8.0)
        .gap(3.0)
        .items_center()
        .role("toolbar")
        .label("Files")
        .child(new.el(app, id, is_wide))
        .child(part())
        .children(DEEDS.map(|command| deed(app, id, command)))
        .child(part())
        .child(sort.el(app, id, is_wide))
        .child(view.el(app, id, is_wide));
    Some(bar)
}

/// Whether the panel `id` can do `command` now. Only the one with the keyboard can do anything to
/// what is chosen; a press on another gives it the keyboard first.
fn can(app: &App, id: Id, command: Command) -> bool {
    app.panels.active() == id && app.can(command)
}

/// The button of `command`, which is done to what is chosen.
fn deed(app: &App, id: Id, command: Command) -> El {
    let key = format!("{id}/bar/{}", command.info().id);
    let button = IconButton::new(&app.look, key, sign(command), command.info().title)
        .keys(keys::caps(&app.keymap, command))
        .ink(app.look.colors.ink);
    button
        .off(!can(app, id, command))
        .on_press(move |app: &mut App, tx: &mut Tx| {
            app.panels.focus(id);
            app.run(command, tx);
        })
        .el()
}

/// What opens a menu below itself.
struct Opener {
    key: &'static str,
    icon: &'static Icon,
    name: &'static str,
    /// What it opens has something in it.
    works: bool,
    open: fn(&mut App, Id, &mut Tx),
}

impl Opener {
    /// The button in the panel `id`, with its name where the bar is `wide`.
    fn el(self, app: &App, id: Id, wide: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let name = wide.then(|| line(self.name, look.label(), c.ink));
        let button = rune::row()
            .key(format!("{id}/{}", self.key))
            .h(28.0)
            .px(6.0)
            .gap(if wide { 7.0 } else { 3.0 })
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .disabled(!self.works)
            .child(rune::icon(self.icon, 16.0).color(c.ink))
            .children(name)
            .child(rune::icon(&icons::CHEVRON_DOWN, 11.0).color(c.quiet));
        // Its name is there to be read, or said where it is not.
        let button = if wide {
            button.label(self.name)
        } else {
            look.told(button, self.name, &[])
        };
        if !self.works {
            return button.opacity(0.4);
        }
        let open = self.open;
        look.answers(button, None)
            .on_press(move |app: &mut App, tx: &mut Tx| open(app, id, tx))
    }
}
