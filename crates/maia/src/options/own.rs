//! Options that are more than a value: the theme, the desktop, updates, the file of the settings.

use std::borrow::Cow;
use std::path::PathBuf;

use maia_base::can;
use maia_config::Command;
use maia_config::settings::{NewTabShows, Settings, Startup};
use maia_desktop::join::Standing;
use maia_desktop::update::State;
use maia_ui::{Button, Select, dot, line, spinner, style, switch};
use rune::{El, Tx};

use super::table::{Deed, Opt, Own};
use super::themes::Themes;
use super::view::{control_of, field, shows, worded};
use super::{Options, actions};
use crate::app::App;
use crate::dialog::News;
use crate::manner;
use crate::palette::Pick;
use crate::place;
use crate::start::VERSION;

/// Lines of what is new that are shown before one updates.
const NOTES: usize = 8;

/// What the option at a row is about, and whether that is a warning.
pub fn about<'a>(app: &'a App, opt: &'a Opt) -> (Cow<'a, str>, bool) {
    let known = app.setup.known.as_ref();
    let missing = known.and_then(|known| known.desktop.missing);
    match &opt.deed {
        Deed::Own(Own::Picker) => match missing {
            Some(words) => (words.into(), true),
            None => (opt.about.into(), false),
        },
        Deed::Own(Own::Default) => match known.and_then(|known| known.desktop.no_folders) {
            Some(words) => (words.into(), true),
            None => (opt.about.into(), false),
        },
        Deed::Own(Own::Editor) => match known.and_then(|known| known.editor.as_deref()) {
            Some(name) => (format!("Empty for {name}. {}", opt.about).into(), false),
            None => (opt.about.into(), false),
        },
        Deed::Own(Own::Install) if known.is_some_and(|known| known.desktop.installed) => (
            "Maia is in ~/.local/bin and among the applications.".into(),
            false,
        ),
        Deed::Own(Own::Update) => update(app),
        Deed::Switch(..)
            if opt.title == "Pictures of authors" && known.is_some_and(|it| !it.curl) =>
        {
            (
                "Needs curl, which isn't installed. Authors keep their letters.".into(),
                true,
            )
        }
        Deed::Choice(..) if opt.title == "Window background" && app.ground.is_refused() => (
            "Solid for now: the system can't do it here, or transparency is turned off.".into(),
            true,
        ),
        _ => (opt.about.into(), false),
    }
}

fn update(app: &App) -> (Cow<'static, str>, bool) {
    let words = match app.setup.update() {
        State::Idle => format!("This is Maia {VERSION}."),
        State::Checking => "Asking GitHub for the latest version.".into(),
        State::Latest => format!("Maia {VERSION} is the latest."),
        State::Available(release) => {
            let notes = release
                .notes
                .lines()
                .map(|line| line.trim_start_matches('#').trim());
            let notes: Vec<&str> = notes.filter(|line| !line.is_empty()).take(NOTES).collect();
            if notes.is_empty() {
                format!("Maia {} is there.", release.number())
            } else {
                notes.join("\n")
            }
        }
        State::Downloading(version) => format!("Downloading {}.", number(&version)),
        State::Installing(version) => format!("Installing {}.", number(&version)),
        State::Ready(version) if can::UPDATE_ON_LEAVING => format!(
            "{} is here and checked. Maia closes, puts it in place and starts again.",
            number(&version)
        ),
        State::Ready(version) => {
            format!(
                "{} is installed and runs from the next start.",
                number(&version)
            )
        }
        State::Failed(words) => return (words.into(), true),
        State::NoWrite(folder) => {
            let words = format!(
                "Maia can't write to {}. Update it the way it was installed.",
                app.short(&folder)
            );
            return (words.into(), true);
        }
    };
    (words.into(), false)
}

fn number(version: &str) -> &str {
    version.trim_start_matches('v')
}

/// How Maia has joined the desktop, when that was looked at.
fn desktop(app: &App) -> Option<&Standing> {
    app.setup.known.as_ref().map(|known| &known.desktop)
}

/// Does what the option is there for, which was found by `typed`.
pub fn act(app: &mut App, own: Own, typed: &str, tx: &mut Tx) {
    match own {
        Own::Theme => {
            let themes = Themes::finding(app, typed);
            app.show_over(themes);
        }
        Own::Actions => {
            let actions = actions::Actions::new(app);
            app.show_over(actions);
        }
        Own::Default => {
            let on = desktop(app).is_some_and(|it| it.default);
            app.open_folders_here(!on);
        }
        Own::Picker => {
            let on = desktop(app).is_some_and(|it| it.picker);
            app.ask_for_files(!on);
        }
        Own::Tour => app.run(Command::WhatsNew, tx),
        Own::Update => app.next_update(tx),
        Own::Install => {
            let on = desktop(app).is_some_and(|it| it.installed);
            app.run(
                if on {
                    Command::Uninstall
                } else {
                    Command::Install
                },
                tx,
            );
        }
        Own::File => app.run(Command::OpenConfig, tx),
        Own::Reset => app.run(Command::ResetConfig, tx),
        Own::Startup | Own::NewTab | Own::Editor => {}
    }
}

/// Runs `command` from Options, which is there again afterwards when that is something to look at.
fn runs(command: Command) -> impl Fn(&mut App, &mut Tx) {
    move |app: &mut App, tx: &mut Tx| {
        app.in_dialog(|_: &mut Options, app| {
            app.run(command, tx);
            News::Some
        });
    }
}

/// What sets the option.
pub fn control(it: &Options, app: &App, at: usize, own: Own, room: f32) -> El {
    let look = &app.look;
    let key = control_of(at);
    let does = presses(own);
    let button = |label: &str| Button::new(look, key.clone(), label);
    let desktop = desktop(app);
    let ready = app.setup.is_ready() && desktop.is_some();
    match own {
        Own::Theme => theme(app, own, at),
        Own::Startup => startup(it, app, at),
        Own::NewTab => new_tab(it, app, at),
        Own::Editor => field(it, app, at, "Code editor", "Found by itself"),
        Own::Actions => {
            let count = app.settings.custom_actions.len();
            let count =
                (count > 0).then(|| line(count.to_string(), style::META, look.colors.quiet));
            rune::row()
                .gap(10.0)
                .items_center()
                .children(count)
                .child(button("Edit").on_press(does).el())
        }
        Own::Default => {
            let on = desktop.is_some_and(|it| it.default);
            let lacks = desktop.is_some_and(|it| it.no_folders.is_some());
            let label = "Open folders in Maia";
            turns(app, at, own, label, [on, !ready || lacks], room)
        }
        Own::Picker => {
            let on = desktop.is_some_and(|it| it.picker);
            let lacks = desktop.is_some_and(|it| it.missing.is_some());
            let label = "Open and Save for other programs";
            turns(app, at, own, label, [on, !ready || lacks && !on], room)
        }
        Own::Tour => pair(
            button("What’s New").on_press(does),
            Button::new(look, format!("{key}/tour"), "Tour").on_press(runs(Command::Welcome)),
        ),
        Own::Update => {
            let (label, busy) = next_step(&app.setup.update(), app.setup.replaces_itself());
            button(&label).busy(busy).on_press(does).el()
        }
        Own::Install => {
            let on = desktop.is_some_and(|it| it.installed);
            button(if on { "Uninstall" } else { "Install" })
                .off(!ready)
                .on_press(does)
                .el()
        }
        Own::File => pair(
            button("Open").on_press(does),
            Button::new(look, format!("{key}/folder"), "Show folder").on_press(
                |app: &mut App, tx: &mut Tx| {
                    app.close_dialog();
                    app.run(Command::RevealConfig, tx);
                },
            ),
        ),
        Own::Reset => button("Reset").on_press(does).el(),
    }
}

fn pair(first: Button<'_>, second: Button<'_>) -> El {
    rune::row().gap(8.0).children([first.el(), second.el()])
}

/// What is pressed for an option.
fn presses(own: Own) -> impl Fn(&mut App, &mut Tx) {
    move |app: &mut App, tx: &mut Tx| {
        app.in_dialog(|it: &mut Options, app| {
            act(app, own, &it.find.text, tx);
            News::Some
        });
    }
}

/// A switch for what the desktop is asked to do, which takes a moment: whether it is on, and whether
/// it cannot be turned.
fn turns(app: &App, at: usize, own: Own, label: &str, [on, off]: [bool; 2], room: f32) -> El {
    let look = &app.look;
    let does = presses(own);
    let control = switch(
        look,
        control_of(at),
        label,
        on,
        move |app: &mut App, _, tx| does(app, tx),
    );
    let busy = (!app.setup.is_ready()).then(|| spinner(look, 14.0, look.colors.quiet));
    let control = worded(look, control, on, room);
    let control = if off {
        control.opacity(0.45).disabled(true).inert()
    } else {
        control
    };
    rune::row()
        .gap(8.0)
        .items_center()
        .children(busy)
        .child(control)
}

/// Three colours of the theme before the button with its name.
fn theme(app: &App, own: Own, at: usize) -> El {
    // The one that is chosen, or in the styles of Windows and macOS the half of it that is seen.
    let (theme, colors) = if app.look.is_windows() || app.look.is_mac() {
        (app.theme(), app.look.colors)
    } else {
        let theme = manner::theme(maia_theme::by_id(manner::chosen(&app.settings)));
        (theme, theme.colors())
    };
    let of = [colors.accent, colors.code.string, colors.code.number];
    let dots = of.map(|color| dot(color, 8.0));
    rune::row()
        .gap(10.0)
        .items_center()
        .child(rune::row().gap(4.0).children(dots))
        .child(
            Button::new(&app.look, control_of(at), theme.name)
                .on_press(presses(own))
                .el(),
        )
}

/// What the button of the updates says, and whether it is at work.
fn next_step(state: &State, replaces: bool) -> (Cow<'static, str>, bool) {
    match state {
        State::Idle => ("Check now".into(), false),
        State::Latest | State::NoWrite(_) => ("Check again".into(), false),
        State::Checking => ("Checking".into(), true),
        State::Available(release) => {
            let does = if replaces { "Update to" } else { "Get" };
            (format!("{does} {}", release.number()).into(), false)
        }
        State::Downloading(_) => ("Downloading".into(), true),
        State::Installing(_) => ("Installing".into(), true),
        State::Ready(_) => ("Restart".into(), false),
        State::Failed(_) => ("Try again".into(), false),
    }
}

/// What the last way of a list says: it asks for a folder.
const A_FOLDER: &str = "A folder…";

/// Asks for the folder that `title` is about, and keeps it with `set`.
fn ask_folder(app: &mut App, title: &'static str, set: fn(&mut Settings, PathBuf)) {
    app.pick_folder_over(Pick {
        title: title.into(),
        yes: "Take this",
        refuses: std::sync::Arc::new(|_| None),
        then: Box::new(move |app, path, _| {
            set(&mut app.settings, path);
            app.keep_settings();
        }),
    });
}

fn startup(it: &Options, app: &App, at: usize) -> El {
    let now = &app.settings.startup;
    let mut ways = vec![Startup::LastSession, Startup::Home, Startup::Computer];
    if matches!(now, Startup::Custom(_)) {
        ways.push(now.clone());
    }
    ways.extend(app.saved.layouts.keys().cloned().map(Startup::Layout));
    let names = ways.iter().map(|way| match way {
        Startup::LastSession => "What the last one did".to_owned(),
        Startup::Home => "The home folder".to_owned(),
        Startup::Computer => "The drives".to_owned(),
        Startup::Custom(path) => place::name(path),
        Startup::Layout(name) => format!("Layout: {name}"),
    });
    let names: Vec<String> = names.chain([A_FOLDER.to_owned()]).collect();
    let place = ways.iter().position(|way| way == now);
    let title = "A first window shows";
    let set = move |app: &mut App, to: usize, _: &mut Tx| {
        let Some(way) = ways.get(to) else {
            return ask_folder(app, title, |settings, path| {
                settings.startup = Startup::Custom(path);
            });
        };
        app.settings.startup = way.clone();
        app.keep_settings();
    };
    Select::new(&app.look, control_of(at), title, names, place)
        .open(it.open == Some(at))
        .width(190.0)
        .el(shows(at), set)
}

fn new_tab(it: &Options, app: &App, at: usize) -> El {
    let mut ways = vec![
        NewTabShows::Current,
        NewTabShows::Home,
        NewTabShows::Computer,
    ];
    let now = app.settings.new_tab.clone();
    if matches!(now, NewTabShows::Custom(_)) {
        ways.push(now.clone());
    }
    let names = ways.iter().map(|way| match way {
        NewTabShows::Current => "The folder of this one".to_owned(),
        NewTabShows::Home => "The home folder".to_owned(),
        NewTabShows::Computer => "The drives".to_owned(),
        NewTabShows::Custom(path) => place::name(path),
    });
    let names: Vec<String> = names.chain([A_FOLDER.to_owned()]).collect();
    let place = ways.iter().position(|way| *way == now);
    let title = "A new tab shows";
    let set = move |app: &mut App, to: usize, _: &mut Tx| {
        let Some(way) = ways.get(to) else {
            return ask_folder(app, title, |settings, path| {
                settings.new_tab = NewTabShows::Custom(path);
            });
        };
        app.settings.new_tab = way.clone();
        app.keep_settings();
    };
    Select::new(&app.look, control_of(at), title, names, place)
        .open(it.open == Some(at))
        .width(190.0)
        .el(shows(at), set)
}
