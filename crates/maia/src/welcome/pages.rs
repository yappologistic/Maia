//! What is on each page.

use maia_base::can;
use maia_config::Command;
use maia_config::settings::{Settings, ThumbMode};
use maia_ui::{Button, Segments, icons, line, style, switch, words};
use rune::{El, Icon, Tx};

use super::drawn::{Card, ROWS, choices, listed, mark, rows};
use super::film::{Film, Scene};
use super::films;
use crate::app::App;
use crate::options::sample;
use crate::start::VERSION;

/// A page.
pub struct Page {
    /// Its heading.
    pub title: &'static str,
    /// What it says.
    pub words: &'static str,
    /// The commands it is about.
    pub commands: &'static [Command],
    /// The seconds that each act of what it shows is on screen; none when nothing goes on.
    pub acts: &'static [f64],
    /// The act that tells the most, for a window in which nothing moves.
    pub tells: usize,
    /// What there is to see and to choose.
    pub shows: fn(&Scene<'_>) -> El,
}

impl Page {
    const fn new(
        title: &'static str,
        words: &'static str,
        commands: &'static [Command],
        shows: fn(&Scene<'_>) -> El,
    ) -> Self {
        Self {
            title,
            words,
            commands,
            acts: &[],
            tells: 0,
            shows,
        }
    }

    const fn film(
        title: &'static str,
        words: &'static str,
        commands: &'static [Command],
        film: Film,
    ) -> Self {
        Self {
            acts: film.acts,
            tells: film.tells,
            ..Self::new(title, words, commands, film.draw)
        }
    }
}

/// What hides a file is its name on one system, and a mark on another.
const SEEN: &str = if can::DOTS_HIDE {
    "Hidden files are the ones whose names begin with a dot, mostly settings. Pictures can show what is on them right in the list."
} else {
    "Hidden files are mostly settings that programs keep. Pictures can show what is on them right in the list."
};

/// The heading of the page of extras and what it says. Maia opens the folders of other programs on
/// some systems only, so there may be one extra less.
const EXTRAS: (&str, &str) = if can::JOIN {
    (
        "Two extras",
        "Both can wait. They are in Options when you want them later.",
    )
} else {
    (
        "One extra",
        "It can wait. It is in Options when you want it later.",
    )
};

/// The tour.
pub const TOUR: &[Page] = &[
    Page::new(
        "Welcome to Maia",
        "A file manager to drive from the keyboard, with the mouse there when you want it. A few choices, then a short look around.",
        &[],
        |it| tile(it.app, None),
    ),
    Page::new(
        "Pick a look",
        "Point at a theme to see the whole window in it. There are many more in Choose Theme.",
        &[Command::ChooseTheme],
        themes,
    ),
    Page::new(
        "A comfortable size",
        "Text and the room around it, together. The window follows as you pick, and keys change it a step at a time later.",
        &[Command::FontBigger, Command::FontSmaller],
        sizes,
    ),
    Page {
        acts: films::CLICKS,
        tells: 3,
        ..Page::new(
            "Opening things",
            "Two clicks open a file, as on most desktops, or one does, as on the web. Enter always opens what the keyboard is at.",
            &[Command::Activate],
            clicks,
        )
    },
    Page::new("What you see", SEEN, &[Command::ToggleHidden], seen),
    Page::new(EXTRAS.0, EXTRAS.1, &[Command::Options], extras),
    Page::film(
        "Go anywhere by typing",
        "Go To finds a folder by a few letters of its name, or takes a path and completes it.",
        &[Command::GoTo, Command::AddressBar],
        films::GO_TO,
    ),
    Page::film(
        "Every command by its name",
        "The palette lists every command with its keys. Run one from there, star it, or give it keys of your own.",
        &[Command::Palette],
        films::PALETTE,
    ),
    Page::film(
        "Two folders side by side",
        "Split the window, and copy or move between the halves. Undo takes back what went wrong.",
        &[
            Command::SplitRight,
            Command::FocusNextPanel,
            Command::CopyToOther,
            Command::Undo,
        ],
        films::BESIDE,
    ),
    Page::film(
        "Look inside without opening",
        "The inspector shows pictures, films, text, code, tables and documents beside the list.",
        &[Command::ToggleInspector],
        films::INSIDE,
    ),
    Page::film(
        "Git where your files are",
        "Each file shows whether it is new or changed, and each folder what changed below it. At the foot are the branch, to switch it, and how much changed, to commit it.",
        &[
            Command::GitChanges,
            Command::GitHistory,
            Command::RecentProjects,
        ],
        films::GIT,
    ),
];

/// What is new.
pub const NEWS: &[Page] = &[
    Page::new(
        "Maia, made anew",
        "The whole window is new, and so is all that works behind it. Your settings, keys, bookmarks and tags are where they were.",
        &[],
        |it| tile(it.app, Some(VERSION)),
    ),
    Page::film(
        "Menus that you can type in",
        "Open the menu of a file and type a few letters of what you want. What you use most can be pinned to the top.",
        &[Command::ContextMenu, Command::MainMenu],
        films::MENU,
    ),
    Page::new(
        "Everything can be found",
        "Options are found by typing, also by what they are about, and each goes back to how it came with one press. Themes show the whole window as you go through them.",
        &[Command::Options, Command::ChooseTheme],
        themes,
    ),
    Page::new(
        "Also new",
        "There is more than fits on a page.",
        &[Command::Palette],
        also,
    ),
];

/// Maia's sign on a tile of its own, and which version it is.
fn tile(app: &App, version: Option<&str>) -> El {
    let look = &app.look;
    let c = &look.colors;
    let tile = rune::row()
        .size(144.0, 144.0)
        .center()
        .child(mark(app, 104.0));
    let version = version.map(|version| {
        let words = rune::row().h(28.0).px(12.0).center().child(line(
            format!("Version {version}"),
            style::LABEL,
            c.ink,
        ));
        look.float(words, 14.0)
    });
    rune::col()
        .items_center()
        .gap(18.0)
        .child(look.float(tile, 32.0))
        .children(version)
}

/// Themes to begin with: the plain ones, and a few that look like nothing else.
const THEMES: [&str; 6] = ["Day", "Night", "Graphite", "TokyoNight", "Mocha", "Paper"];

fn themes(it: &Scene<'_>) -> El {
    let app = it.app;
    let kept = app.theme().id;
    let theme = |at: usize| THEMES.get(at).map(|id| maia_theme::by_id(id));
    let cards = THEMES.iter().map(|id| {
        let theme = maia_theme::by_id(id);
        // Within the line around the card, which says which one is chosen.
        let picture = sample(&app.look, theme).w_full().h(112.0);
        Card {
            picture: rune::el().px(5.0).pt(5.0).child(picture),
            name: theme.name,
            about: "",
            is_chosen: theme.id == kept,
        }
    });
    let cards = choices(
        app,
        "tour/theme",
        "Theme",
        it.room[0],
        cards.collect(),
        move |app, at| {
            if let Some(theme) = theme(at) {
                app.keep_theme(theme);
            }
        },
        Some(|app, at| {
            app.try_theme(
                at.and_then(|at| THEMES.get(at))
                    .map(|id| maia_theme::by_id(id)),
            );
        }),
    );
    let follow = said(
        app,
        "Follow the desktop",
        "Light or dark as the desktop is, now and when it changes",
        app.settings.follow_system_theme,
        |settings, on| settings.follow_system_theme = on,
    );
    rune::col().w_full().gap(16.0).child(cards).child(follow)
}

/// Sizes of text and the room between rows that go together.
const SIZES: [(&str, f32, f32); 3] = [
    ("Compact", 11.0, 0.9),
    ("Standard", 12.0, 1.0),
    ("Roomy", 14.0, 1.25),
];

fn sizes(it: &Scene<'_>) -> El {
    let app = it.app;
    let now = [app.settings.font_size, app.settings.spacing];
    let cards = SIZES.iter().map(|(name, text, between)| Card {
        picture: rows(app, *text, *between),
        name,
        about: "",
        is_chosen: (now[0] - text).abs() < 0.01 && (now[1] - between).abs() < 0.01,
    });
    let cards = choices(
        app,
        "tour/size",
        "Size",
        it.room[0],
        cards.collect(),
        |app, at| {
            if let Some((_, text, between)) = SIZES.get(at) {
                (app.settings.font_size, app.settings.spacing) = (*text, *between);
                app.keep_settings();
            }
        },
        None,
    );
    let moves = said(
        app,
        "Animations",
        "Things move to where they go",
        app.settings.animations,
        |settings, on| settings.animations = on,
    );
    rune::col().w_full().gap(16.0).child(cards).child(moves)
}

fn clicks(it: &Scene<'_>) -> El {
    let app = it.app;
    let one = app.settings.single_click;
    let card = |is_one: bool, name, about| Card {
        picture: films::click(it, !is_one, ROWS),
        name,
        about,
        is_chosen: one == is_one,
    };
    let cards = vec![
        card(false, "Two clicks", "One click chooses"),
        card(true, "One click", "Opens at once"),
    ];
    let cards = choices(
        app,
        "tour/clicks",
        "Opening",
        it.room[0],
        cards,
        |app, at| {
            app.settings.single_click = at == 1;
            app.keep_settings();
        },
        None,
    );
    // Its room is there before, so that the cards stay where they are.
    let only = if one {
        said(
            app,
            "Only folders",
            "Files still take two clicks, so one chooses them",
            app.settings.single_click_folders_only,
            |settings, on| settings.single_click_folders_only = on,
        )
    } else {
        rune::el().h(SAID)
    };
    rune::col().w_full().gap(16.0).child(cards).child(only)
}

/// Where lists show small pictures, and how that is said.
const PICTURES: [(ThumbMode, &str); 3] = [
    (ThumbMode::LocalDisks, "On this computer"),
    (ThumbMode::AllDrives, "Everywhere"),
    (ThumbMode::Never, "Nowhere"),
];

fn seen(it: &Scene<'_>) -> El {
    let app = it.app;
    let look = &app.look;
    let shown = app.settings.show_hidden;
    let card = |hidden, name| Card {
        picture: listed(app, hidden),
        name,
        about: "",
        is_chosen: shown == hidden,
    };
    let cards = choices(
        app,
        "tour/hidden",
        "Hidden files",
        it.room[0],
        vec![card(false, "Leave them out"), card(true, "Show them")],
        |app, at| {
            app.settings.show_hidden = at == 1;
            app.keep_settings();
        },
        None,
    );
    let now = PICTURES
        .iter()
        .position(|(mode, _)| *mode == app.settings.thumbnails);
    let where_to = Segments::new(
        look,
        "tour/pictures",
        "Small pictures in lists",
        PICTURES.map(|(_, name)| name),
        now.unwrap_or(0),
    );
    let where_to = where_to.fills().el(|app: &mut App, at, _: &mut Tx| {
        if let Some((mode, _)) = PICTURES.get(at) {
            app.settings.thumbnails = *mode;
            app.keep_settings();
        }
    });
    let pictures = rune::col()
        .w_full()
        .gap(8.0)
        .child(line(
            "Small pictures in lists",
            style::LABEL,
            look.colors.ink,
        ))
        .child(where_to);
    rune::col().w_full().gap(24.0).child(cards).child(pictures)
}

fn extras(it: &Scene<'_>) -> El {
    let app = it.app;
    let known = app.setup.known.as_ref();
    let folders = can::JOIN.then(|| {
        row(
            app,
            "Open folders in Maia",
            "Also when another program or the desktop opens one",
            known.is_some_and(|known| known.desktop.default),
            known.is_none() || !app.setup.is_ready(),
            App::open_folders_here,
        )
    });
    let meaning = said(
        app,
        "Search by what files are about",
        "With a model on this computer, through Ollama. Nothing leaves it",
        app.settings.semantic_search,
        |settings, on| settings.semantic_search = on,
    );
    let card = |icon, of: El| {
        let row = rune::row().w_full().gap(16.0).items_center();
        card(app, row.child(badge(app, icon)).child(of.grow(1.0)))
    };
    rune::col()
        .max_w(560.0)
        .w_full()
        .gap(12.0)
        .children(folders.map(|folders| card(&icons::FOLDER_OPEN, folders)))
        .child(card(&icons::SPARKLES, meaning))
}

fn also(it: &Scene<'_>) -> El {
    let app = it.app;
    let look = &app.look;
    let of = [
        (
            &icons::KEYBOARD,
            "Keys",
            "The keys of every command stand in Options, and are found by typing",
        ),
        (
            &icons::SEARCH,
            "Finding",
            "Tabs, marks, layouts and folders used before are found the same way",
        ),
        (
            &icons::ROTATE_CCW,
            "Settings",
            "Each one can be put back by itself",
        ),
        (
            &icons::EYE,
            "Screen readers",
            "They can read the window and press what is in it",
        ),
    ];
    let cards = of.map(|(icon, name, about)| {
        let text = rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(1.0)
            .child(line(name, style::LABEL, look.colors.ink))
            .child(words(about, style::TEXT, look.colors.quiet));
        let row = rune::row().w_full().gap(16.0).items_center();
        card(app, row.child(badge(app, icon)).child(text))
    });
    let all = Button::new(look, "tour/keys", "Keys of all commands")
        .on_press(|app: &mut App, tx: &mut Tx| {
            app.show_options(crate::options::Part::Keys, tx);
        })
        .el();
    rune::col()
        .max_w(560.0)
        .w_full()
        .gap(12.0)
        .children(cards)
        .child(rune::row().pt(4.0).child(all))
}

/// Something that stands by itself on the page.
fn card(app: &App, of: El) -> El {
    let look = &app.look;
    of.px(16.0)
        .py(12.0)
        .radius(look.corner(style::MENU))
        .border(1.0, look.colors.line)
}

/// A sign on a ground of its own.
fn badge(app: &App, icon: &'static Icon) -> El {
    let look = &app.look;
    let c = &look.colors;
    rune::row()
        .size(40.0, 40.0)
        .center()
        .radius(look.corner(style::MENU))
        .fill(c.accent.alpha(0.14))
        .child(rune::icon(icon, 20.0).color(c.accent_text))
}

/// The height of a switch with what it is about.
const SAID: f32 = 48.0;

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
        .min_h(SAID)
        .px(4.0)
        .gap(16.0)
        .items_center()
        .child(text)
        .child(turn)
}
