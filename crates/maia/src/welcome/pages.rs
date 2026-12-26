//! What is on each page.

use maia_config::Command;
use maia_config::settings::{Settings, ThumbMode};
use maia_ui::{Button, icons, line, style, switch, words};
use rune::{El, Icon, Tx};

use super::drawn::{
    beside, choices, commands, folders, git, listed, look_inside, mark, small_window,
};
use crate::app::App;
use crate::options::sample;

/// A page.
pub struct Page {
    /// Its heading.
    pub title: &'static str,
    /// What it says.
    pub words: &'static str,
    /// The commands it is about.
    pub commands: &'static [Command],
    /// What there is to see and to choose, in a room so wide.
    pub shows: fn(&App, f32) -> El,
}

/// The tour.
pub const TOUR: &[Page] = &[
    Page {
        title: "Welcome to Maia",
        words: "A file manager to drive from the keyboard, with the mouse there when you want it. A few choices, then a short look around.",
        commands: &[],
        shows: |app, _| mark(app, 128.0),
    },
    Page {
        title: "Pick a look",
        words: "The window changes with it. There are many more themes in Choose Theme.",
        commands: &[Command::ChooseTheme],
        shows: themes,
    },
    Page {
        title: "A comfortable size",
        words: "Text and the room around it, together. Keys change it a step at a time later.",
        commands: &[Command::FontBigger, Command::FontSmaller],
        shows: sizes,
    },
    Page {
        title: "Opening things",
        words: "Two clicks open a file, as on most desktops, or one does, as on the web. Enter always opens what the keyboard is at.",
        commands: &[Command::Activate],
        shows: clicks,
    },
    Page {
        title: "What you see",
        words: "Hidden files are the ones whose names begin with a dot, mostly settings. Pictures can show what is on them right in the list.",
        commands: &[Command::ToggleHidden],
        shows: seen,
    },
    Page {
        title: "Two extras",
        words: "Both can wait. They are in Options when you want them later.",
        commands: &[Command::Options],
        shows: extras,
    },
    Page {
        title: "Go anywhere by typing",
        words: "Go To finds a folder by a few letters of its name, or takes a path and completes it.",
        commands: &[Command::GoTo, Command::AddressBar],
        shows: |app, room| {
            let found = [
                ("Holiday photos", "~/Pictures"),
                ("House", "~/Documents"),
                ("Home videos", "~/Videos"),
            ];
            folders(app, room, "ho", &found)
        },
    },
    Page {
        title: "Every command by its name",
        words: "The palette lists every command with its keys. Run one from there, star it, or give it keys of your own.",
        commands: &[Command::Palette],
        shows: |app, room| {
            let found = [
                Command::CompressZip,
                Command::CopyToOther,
                Command::CopyPath,
            ];
            commands(app, room, "co", &found)
        },
    },
    Page {
        title: "Two folders side by side",
        words: "Split the window, and copy or move between the halves. Undo takes back what went wrong.",
        commands: &[Command::SplitRight, Command::FocusNextPanel, Command::Undo],
        shows: beside,
    },
    Page {
        title: "Look inside without opening",
        words: "The inspector shows pictures, films, text, code, tables and documents beside the list.",
        commands: &[Command::ToggleInspector],
        shows: look_inside,
    },
    Page {
        title: "Git where your files are",
        words: "Each file shows whether it is new or changed, and each folder what changed below it.",
        commands: &[Command::OnlyChanged, Command::RecentProjects],
        shows: git,
    },
];

/// What is new.
pub const NEWS: &[Page] = &[
    Page {
        title: "Maia, made anew",
        words: "The whole window is new, and so is all that works behind it. Your settings, keys, bookmarks and tags are where they were.",
        commands: &[],
        shows: |app, _| mark(app, 128.0),
    },
    Page {
        title: "Menus that you can type in",
        words: "Open the menu of a file and type a few letters of what you want. What you use most can be pinned to the top.",
        commands: &[Command::ContextMenu, Command::MainMenu],
        shows: |app, room| {
            let found = [Command::Copy, Command::CopyPath, Command::CompressZip];
            commands(app, room, "co", &found)
        },
    },
    Page {
        title: "Everything can be found",
        words: "Options are found by typing, also by what they are about, and each goes back to how it came with one press. Themes show the whole window as you go through them.",
        commands: &[Command::Options, Command::ChooseTheme],
        shows: themes,
    },
    Page {
        title: "Also new",
        words: "There is more than fits on a page.",
        commands: &[Command::Palette],
        shows: also,
    },
];

/// Themes to begin with: the plain ones, and a few that look like nothing else.
const THEMES: [&str; 6] = ["Day", "Night", "Graphite", "TokyoNight", "Mocha", "Paper"];

fn themes(app: &App, room: f32) -> El {
    let now = app.theme().id;
    let all: Vec<&'static maia_theme::Theme> =
        THEMES.iter().map(|id| maia_theme::by_id(id)).collect();
    let cards = all.iter().map(|theme| {
        let picture = sample(&app.look, theme).w_full().h(80.0);
        // Within the line around the card, which says which one is chosen.
        let picture = rune::el().px(4.0).pt(4.0).child(picture);
        (picture, theme.name, "", theme.id == now)
    });
    let cards = choices(
        app,
        "tour/theme",
        "Theme",
        room,
        cards.collect(),
        move |app, at| {
            if let Some(theme) = all.get(at) {
                app.keep_theme(theme);
            }
        },
    );
    let follow = said(
        app,
        "Follow the desktop",
        "Light or dark as the desktop is, now and when it changes",
        app.settings.follow_system_theme,
        |settings, on| settings.follow_system_theme = on,
    );
    rune::col().w_full().gap(12.0).child(cards).child(follow)
}

/// Sizes of text and the room between rows that go together.
const SIZES: [(&str, f32, f32); 3] = [
    ("Compact", 11.0, 0.9),
    ("Standard", 12.0, 1.0),
    ("Roomy", 14.0, 1.25),
];

fn sizes(app: &App, room: f32) -> El {
    let now = [app.settings.font_size, app.settings.spacing];
    let cards = SIZES.iter().map(|(name, text, between)| {
        let on = (now[0] - text).abs() < 0.01 && (now[1] - between).abs() < 0.01;
        let share = text / 12.0;
        (small_window(app, share, *between), *name, "", on)
    });
    let cards = choices(
        app,
        "tour/size",
        "Size",
        room,
        cards.collect(),
        |app, at| {
            if let Some((_, text, between)) = SIZES.get(at) {
                (app.settings.font_size, app.settings.spacing) = (*text, *between);
                app.keep_settings();
            }
        },
    );
    let moves = said(
        app,
        "Animations",
        "Things move to where they go",
        app.settings.animations,
        |settings, on| settings.animations = on,
    );
    rune::col().w_full().gap(12.0).child(cards).child(moves)
}

fn clicks(app: &App, room: f32) -> El {
    let one = app.settings.single_click;
    let sign = |icon: &'static Icon| {
        rune::row()
            .h(84.0)
            .center()
            .child(rune::icon(icon, 30.0).color(app.look.colors.accent_text))
    };
    let cards = vec![
        (
            sign(&icons::MOUSE_POINTER_2),
            "Two clicks",
            "One click chooses",
            !one,
        ),
        (
            sign(&icons::MOUSE_POINTER_CLICK),
            "One click",
            "Opens at once",
            one,
        ),
    ];
    let cards = choices(app, "tour/clicks", "Opening", room, cards, |app, at| {
        app.settings.single_click = at == 1;
        app.keep_settings();
    });
    let only = one.then(|| {
        said(
            app,
            "Only folders",
            "Files still take two clicks, so one chooses them",
            app.settings.single_click_folders_only,
            |settings, on| settings.single_click_folders_only = on,
        )
    });
    rune::col().w_full().gap(12.0).child(cards).children(only)
}

fn seen(app: &App, room: f32) -> El {
    let shown = app.settings.show_hidden;
    let cards = vec![
        (listed(app, false), "Leave them out", "", !shown),
        (listed(app, true), "Show them", "", shown),
    ];
    let cards = choices(
        app,
        "tour/hidden",
        "Hidden files",
        room,
        cards,
        |app, at| {
            app.settings.show_hidden = at == 1;
            app.keep_settings();
        },
    );
    let pictures = said(
        app,
        "Pictures in lists",
        "Small pictures of photos, films and documents",
        app.settings.thumbnails != ThumbMode::Never,
        |settings, on| {
            settings.thumbnails = if on {
                ThumbMode::LocalDisks
            } else {
                ThumbMode::Never
            };
        },
    );
    rune::col().w_full().gap(12.0).child(cards).child(pictures)
}

fn extras(app: &App, _: f32) -> El {
    let known = app.setup.known.as_ref();
    let on = known.is_some_and(|known| known.default);
    let folders = row(
        app,
        "Open folders in Maia",
        "Also when another program or the desktop opens one",
        on,
        known.is_none() || !app.setup.is_ready(),
        App::open_folders_here,
    );
    let meaning = said(
        app,
        "Search by what files are about",
        "With a model on this computer, through Ollama. Nothing leaves it",
        app.settings.semantic_search,
        |settings, on| settings.semantic_search = on,
    );
    rune::col().w_full().gap(4.0).child(folders).child(meaning)
}

fn also(app: &App, _: f32) -> El {
    let look = &app.look;
    let of = [
        (
            &icons::KEYBOARD,
            "The keys of every command stand in Options, and are found by typing",
        ),
        (
            &icons::SEARCH,
            "Tabs, marks, layouts and folders used before are found the same way",
        ),
        (&icons::ROTATE_CCW, "Each setting can be put back by itself"),
        (
            &icons::EYE,
            "Screen readers can read the window and press what is in it",
        ),
    ];
    let rows = of.map(|(icon, what)| {
        rune::row()
            .w_full()
            .gap(12.0)
            .py(8.0)
            .items_center()
            .child(rune::icon(icon, 18.0).color(look.colors.accent_text))
            .child(
                words(what, style::TEXT, look.colors.ink)
                    .shrink()
                    .min_w(0.0),
            )
    });
    let all = Button::new(look, "tour/keys", "Keys of all commands")
        .on_press(|app: &mut App, tx: &mut Tx| {
            app.show_options(crate::options::Part::Keys, tx);
        })
        .el();
    rune::col()
        .max_w(440.0)
        .w_full()
        .children(rows)
        .child(rune::row().pt(12.0).child(all))
}

/// A switch for a setting, with what it is about.
fn said(
    app: &App,
    name: &'static str,
    about: &'static str,
    on: bool,
    set: fn(&mut Settings, bool),
) -> El {
    row(app, name, about, on, false, move |app, on| {
        set(&mut app.settings, on);
        app.keep_settings();
    })
}

fn row(
    app: &App,
    name: &'static str,
    about: &'static str,
    on: bool,
    off: bool,
    set: impl Fn(&mut App, bool) + 'static,
) -> El {
    let look = &app.look;
    let c = &look.colors;
    let text = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(line(name, style::LABEL, c.ink).a11y_hidden())
        .child(words(about, style::META, c.quiet));
    let turn = switch(
        look,
        format!("tour/{name}"),
        name,
        on,
        move |app: &mut App, on, _: &mut Tx| {
            set(app, on);
        },
    );
    let turn = if off {
        turn.opacity(0.45).disabled(true).inert()
    } else {
        turn
    };
    rune::row()
        .w_full()
        .min_h(48.0)
        .px(4.0)
        .gap(16.0)
        .items_center()
        .child(text)
        .child(turn)
}
