//! What there is to choose on the steps of the tour. It is what Options has, set the same way.

use maia_base::can;
use maia_config::Command;
use maia_config::settings::ThumbMode;
use maia_desktop::join;
use maia_ui::{Button, Kind, style};
use rune::{El, Tx};

use super::parts::{self, kept, one_of, turned};
use crate::app::App;
use crate::keys;
use crate::manner;
use crate::options::themes::Themes;
use crate::size;

/// The sizes to choose from, each a share of the usual one, and the room between rows that goes
/// with it.
const SIZES: [(f32, f32); 5] = [(0.7, 0.9), (0.8, 0.9), (0.9, 0.9), (1.0, 1.0), (1.2, 1.25)];

/// The choices of "Make it yours", `room` wide.
pub fn looks(app: &App, room: f32) -> El {
    let look = &app.look;
    let set = &app.settings;
    let all = Button::new(look, "tour/themes", "All Themes…")
        .kind(Kind::Plain)
        .on_press(|app: &mut App, _: &mut Tx| {
            let themes = Themes::open(app);
            app.show_over(themes);
        })
        .el();
    let head = rune::row()
        .w_full()
        .h(style::HIGH)
        .items_center()
        .child(parts::part(look, "Theme"))
        .child(rune::spacer())
        .child(all);
    // The nearest is marked, if it is near: there were others to choose from before.
    let now = SIZES.iter().position(|(share, between)| {
        (size::share(set.font_size) - share).abs() < 0.05 && (set.spacing - between).abs() < 0.01
    });
    let size = one_of(
        app,
        "Size",
        "Of everything, and the room between rows",
        ["70 %", "80 %", "90 %", "100 %", "120 %"],
        now,
        room,
        |settings, at| {
            if let Some((share, between)) = SIZES.get(at) {
                (settings.font_size, settings.spacing) = (size::of(*share), *between);
            }
        },
    );
    let follow = kept(
        app,
        [
            "Follow the desktop",
            "Light or dark as the desktop is, now and when it changes",
        ],
        manner::follows_desktop(set),
        manner::follow_desktop,
    );
    let moves = kept(
        app,
        ["Animations", "Things move to where they go"],
        set.animations,
        |settings, on| settings.animations = on,
    );
    rune::col()
        .w_full()
        .gap(if look.is_windows() { 4.0 } else { 0.0 })
        .child(head)
        .child(parts::themes(app, room).mt(4.0).mb(10.0))
        .child(size)
        .child(follow)
        .child(moves)
}

/// Where lists show small pictures, and how that is said.
const PICTURES: [ThumbMode; 3] = [
    ThumbMode::LocalDisks,
    ThumbMode::AllDrives,
    ThumbMode::Never,
];

/// The choices of "How it behaves", `room` wide.
pub fn behaves(app: &App, room: f32) -> El {
    let look = &app.look;
    let set = &app.settings;
    // Return gives a name in the style of macOS.
    let opens = if look.is_mac() {
        maia_ui::chord(&keys::caps(&app.keymap, Command::Activate).join("+"))
    } else {
        "Enter".to_owned()
    };
    let opens = format!("{opens} always opens what the keyboard is at");
    let clicks = one_of(
        app,
        "Opening",
        &opens,
        ["Two clicks", "One click"],
        Some(usize::from(set.single_click)),
        room,
        |settings, at| settings.single_click = at == 1,
    );
    // It is there before, so that the others stay where they are.
    let only = turned(
        app,
        [
            "One click for folders only",
            "Files still take two, so one chooses them",
        ],
        set.single_click && set.single_click_folders_only,
        !set.single_click,
        |app, on| {
            app.settings.single_click_folders_only = on;
            app.keep_settings();
        },
    );
    // What hides a file is its name on one system, and a mark on another.
    let about = if can::DOTS_HIDE {
        "Those whose names begin with a dot, mostly settings"
    } else {
        "Mostly settings that programs keep"
    };
    let hidden = kept(
        app,
        ["Show hidden files", about],
        set.show_hidden,
        |settings, on| settings.show_hidden = on,
    );
    let pictures = one_of(
        app,
        "Small pictures in lists",
        "What is on them, right in the list",
        ["Local drives", "Everywhere", "Never"],
        PICTURES.iter().position(|mode| *mode == set.thumbnails),
        room,
        |settings, at| {
            if let Some(mode) = PICTURES.get(at) {
                settings.thumbnails = *mode;
            }
        },
    );
    rune::col()
        .w_full()
        .gap(if look.is_windows() { 4.0 } else { 2.0 })
        .child(clicks)
        .child(only)
        .child(hidden)
        .child(pictures)
}

/// What there is on this system besides, all of it a switch.
pub fn extras(app: &App) -> El {
    let known = app.setup.known.as_ref();
    let folders = can::OPEN_FOLDERS.then(|| {
        let lacks = known.and_then(|known| known.desktop.no_folders);
        // What is said at the foot of the window is under the tour now.
        let failed = app.setup.no_folders.as_deref();
        turned(
            app,
            [
                "Open folders in Maia",
                failed.or(lacks).unwrap_or(join::FOLDERS_SHORT),
            ],
            known.is_some_and(|known| known.desktop.default),
            known.is_none() || lacks.is_some() || !app.setup.is_ready(),
            App::open_folders_here,
        )
    });
    let looks = kept(
        app,
        [
            "Look for updates every day",
            "Asks GitHub, and installs nothing by itself",
        ],
        app.settings.check_updates,
        |settings, on| settings.check_updates = on,
    );
    let meaning = kept(
        app,
        [
            "Search by what files are about",
            "With a model on this computer, through Ollama",
        ],
        app.settings.semantic_search,
        |settings, on| settings.semantic_search = on,
    );
    rune::col()
        .w_full()
        .gap(if app.look.is_windows() { 4.0 } else { 0.0 })
        .children(folders)
        .child(looks)
        .child(meaning)
}
