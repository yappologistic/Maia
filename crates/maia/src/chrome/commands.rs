//! The command bar of a panel in the manner of Windows: what can be done to files, below the
//! path. All of it are commands that the menus and the keys have too.

use maia_config::Command;
use maia_ui::{IconButton, Look, dot, icons, line, style};
use rune::{El, Icon, Tx};

use super::tools;
use crate::app::App;
use crate::frame::{Rect, mac};
use crate::keys;
use crate::menus::Where;
use crate::palette::sign;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Tab;

/// How high it is without the line below it, and how high the bar of the path is over it. The two
/// are one head.
const HIGH: f32 = 38.0;
const PATH: f32 = 42.0;
/// A bar as wide as this has words beside the signs of what opens a menu.
const WORDS: f32 = 480.0;
/// A narrower one has no room for all its signs, and is not there: the menu has all of it.
const LEAST: f32 = 316.0;
/// The same for how high the panel is.
const LEAST_HIGH: f32 = 260.0;
/// What is done to files in a folder, in the order of the bar.
const IN_FOLDER: [Command; 5] = [
    Command::Cut,
    Command::Copy,
    Command::Paste,
    Command::Rename,
    Command::Trash,
];
/// The same in an archive: things are copied out of it, not cut, and it keeps nothing in the trash.
const IN_ARCHIVE: [Command; 4] = [
    Command::Copy,
    Command::Paste,
    Command::Rename,
    Command::DeletePermanent,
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
        PATH
    } else {
        style::TOOLS
    }
}

/// How much the head of `panel` at `rect` takes from it: the path, the bar where it is there, and
/// the line below them.
pub fn head_high(app: &App, panel: &Panel, rect: Rect) -> f32 {
    if app.look.is_mac() {
        let tabs = if panel.tabs().len() > 1 {
            mac::TABS
        } else {
            0.0
        };
        return (mac::BAR + tabs).min(rect.h);
    }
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
    let is_wide = rect.w >= WORDS;
    let part = || {
        let line = rune::el().size(look.hair(), look.seen(20.0)).mx(4.0);
        line.fill(look.colors.line)
    };
    let deeds: Vec<El> = match app.place_of(panel.tab()) {
        // Things there are brought back or go for good, and nothing else is done with them.
        Where::Trash => vec![
            named(app, id, Command::RestoreTrash, "Restore", is_wide),
            named(app, id, Command::DeletePermanent, "Delete", is_wide),
            part(),
            // It has the same sign as the one before, so its word is always there.
            named(app, id, Command::EmptyTrash, "Empty", true),
        ],
        place => {
            let deeds: &[Command] = if place == Where::Archive {
                &IN_ARCHIVE
            } else {
                &IN_FOLDER
            };
            let new = [new(app, id).el(app, id, is_wide), part()];
            new.into_iter()
                .chain(deeds.iter().map(|command| deed(app, id, *command)))
                .collect()
        }
    };
    let view = view(panel.tab()).el(app, id, is_wide);
    let bar = rune::row()
        .key(format!("commands/{id}"))
        .size(rect.w, HIGH)
        .px(8.0)
        .gap(3.0)
        .items_center()
        .role("toolbar")
        .label("Files")
        .children(deeds)
        .child(part())
        .child(sort().el(app, id, is_wide))
        .child(tools::with_quick_menu(view, id))
        .child(rune::el().grow(1.0))
        .children((rect.w >= tools::TIGHT).then(|| tools::beside_button(app, panel)));
    Some(bar)
}

/// Gives the keyboard to the panel `id`, whose button was pressed. False when that is gone: another
/// command may have closed it since the button was drawn, and nothing is done in another in its
/// place.
fn is_taken_by(app: &mut App, id: Id) -> bool {
    app.panels.focus(id);
    app.panels.active() == id
}

/// Does `command` in the panel `id`, for what is chosen there.
pub(super) fn press(app: &mut App, id: Id, command: Command, tx: &mut Tx) {
    // The second press of a double click would be for what comes after what the first took away. A
    // key that is held does not go on either.
    if !is_taken_by(app, id) {
        return;
    }
    if tx.press_clicks() < 2 {
        app.run(command, tx);
    } else if matches!(command, Command::NewFolder | Command::NewFile) {
        app.ask_name_again(tx);
    }
}

/// The button of `command`, which is done to what is chosen, as a sign.
fn deed(app: &App, id: Id, command: Command) -> El {
    IconButton::new(
        &app.look,
        key(id, command),
        sign(command),
        command.info().title,
    )
    .keys(keys::caps(&app.keymap, command))
    .ink(app.look.colors.ink)
    .off(!app.can_in(id, command))
    .on_press(move |app: &mut App, tx: &mut Tx| press(app, id, command, tx))
    .el()
}

/// The same with `word` beside the sign where the bar is `wide`.
fn named(app: &App, id: Id, command: Command, word: &'static str, wide: bool) -> El {
    let (look, title) = (&app.look, command.info().title);
    let button = Named {
        key: key(id, command),
        icon: sign(command),
        word: wide.then_some(word),
        dotted: false,
        main: false,
        open: None,
    };
    let button = look.told(button.el(look), title, &keys::caps(&app.keymap, command));
    if !app.can_in(id, command) {
        return off(button);
    }
    look.answers(button, None)
        .on_press(move |app: &mut App, tx: &mut Tx| press(app, id, command, tx))
}

fn key(id: Id, command: Command) -> String {
    format!("{id}/bar/{}", command.info().id)
}

/// A button that nothing can be done with now.
fn off(button: El) -> El {
    button.disabled(true).opacity(0.4)
}

/// A button with a word beside its sign, as far as the bar has room for it.
struct Named {
    key: String,
    icon: &'static Icon,
    word: Option<&'static str>,
    /// There is more to it than usual, which its help tells.
    dotted: bool,
    /// The sign is in the accent: there is one such button in a bar.
    main: bool,
    /// Whether what it opens is open, for one that opens something.
    open: Option<bool>,
}

impl Named {
    fn el(self, look: &Look) -> El {
        let c = &look.colors;
        let ink = if self.main { c.accent_text } else { c.ink };
        // Signs are drawn for this size, and sharp at no other near it.
        let side = look.seen(16.0);
        let mut sign = rune::el()
            .size(side, side)
            .child(rune::icon(self.icon, side).color(ink));
        if self.dotted {
            let dot = dot(c.accent, 6.0);
            sign = sign.child(dot.pin(None, Some(-2.0), Some(-3.0), None));
        }
        let word = self.word.map(|word| line(word, look.label(), c.ink));
        let chevron = || rune::icon(&icons::CHEVRON_DOWN, 11.0).color(c.quiet);
        let button = rune::row()
            .key(self.key)
            .h(28.0)
            .px(6.0)
            .gap(if word.is_some() { 7.0 } else { 3.0 })
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .child(sign)
            .children(word)
            .children(self.open.is_some().then(chevron));
        match self.open {
            Some(is_open) => button.expanded(is_open),
            None => button,
        }
    }
}

/// What opens a menu below itself.
struct Opener {
    key: &'static str,
    icon: &'static Icon,
    name: &'static str,
    /// What there is to say of it besides its name.
    more: Option<&'static str>,
    /// It is the main one of its bar.
    main: bool,
    /// What it opens has something in it.
    works: bool,
    open: fn(&mut App, Id, &mut Tx),
}

fn new(app: &App, id: Id) -> Opener {
    Opener {
        key: "new",
        icon: &icons::CIRCLE_PLUS,
        name: "New",
        more: None,
        main: true,
        works: app.can_in(id, Command::NewFolder) || app.can_in(id, Command::NewFile),
        open: App::new_menu,
    }
}

fn sort() -> Opener {
    Opener {
        key: "sort",
        icon: &icons::ARROW_DOWN_A_Z,
        name: "Sort",
        more: None,
        main: false,
        works: true,
        open: App::sort_menu,
    }
}

fn view(tab: &Tab) -> Opener {
    Opener {
        key: "view",
        icon: tools::mode_icon(tab.mode()),
        name: "View",
        more: tab.scope.map(tools::view_help),
        main: false,
        works: true,
        open: App::view_menu,
    }
}

impl Opener {
    /// The button in the panel `id`, with its name where the bar is `wide`.
    fn el(self, app: &App, id: Id, wide: bool) -> El {
        let look = &app.look;
        let key = format!("{id}/{}", self.key);
        let is_open = app.is_open_under(&key);
        let button = Named {
            key,
            icon: self.icon,
            word: wide.then_some(self.name),
            dotted: self.more.is_some(),
            main: self.main,
            open: Some(is_open),
        };
        let button = button.el(look);
        // Its name is there to be read, or said where it is not.
        let button = match self.more {
            None if wide => button.label(self.name),
            more => look.told(button, more.unwrap_or(self.name), &[]),
        };
        if !self.works {
            return off(button);
        }
        let open = self.open;
        look.answers(button, is_open.then_some(look.colors.press))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                if is_taken_by(app, id) {
                    open(app, id, tx);
                }
            })
    }
}
