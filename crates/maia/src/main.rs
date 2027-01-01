//! Maia, a file manager: the window and what happens in it.

// Windows opens a console for every program that does not say this. What is written comes out in
// the one Maia was started from, see `start`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![expect(
    unreachable_pub,
    reason = "nobody uses a program from outside; `pub` marks what its other modules may"
)]

mod act;
mod app;
mod ask;
mod astray;
mod beside;
mod chrome;
mod clipboard;
mod code;
mod dialog;
mod dress;
mod early;
mod engines;
mod files;
mod find;
mod finder;
mod frame;
mod git;
mod ground;
mod hints;
mod input;
mod inside;
mod inspect;
mod jobs;
mod keep;
mod keys;
mod kinds;
mod knowledge;
mod later;
mod list;
mod manner;
mod menus;
mod missing;
mod notches;
mod notice;
mod options;

mod page;
mod palette;
mod panel;
mod panels;
mod place;
mod places;
mod pointer;
mod popup;
mod quit;
mod rename;
mod repeat;
#[cfg(any(test, feature = "pictures"))]
mod scenes;
#[cfg(any(test, feature = "pictures"))]
mod settle;
mod setup;
mod sidebar;
mod signs;
mod size;
mod start;
mod state;
mod sys;
mod tab;
mod terminal;
#[cfg(test)]
mod tests;
mod view;
mod views;
mod welcome;
mod windows;
mod writes;

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

use maia_base::{can, signals};
use maia_desktop::single::Listener;
use rune::{App as Window, AppSpec, RunOptions, Waker, WindowSpec};

use app::App;
use engines::Surroundings;
use keep::Screen;

/// The size of the first window, and the least one can be made.
const SIZE: (f32, f32) = (1180.0, 760.0);
const LEAST: (f32, f32) = (420.0, 320.0);
/// What the desktop knows Maia by: the name of its entry in the menus.
const ID: &str = "io.github.yappologistic.Maia";

fn main() -> ExitCode {
    maia_base::memory::tune();
    // The tools that make pictures have a command line of their own; with this it is Maia's.
    #[cfg(feature = "pictures")]
    if std::env::var_os("MAIA_START").is_none() {
        dressed(Window::new(spec(App::begin))).run();
        return ExitCode::SUCCESS;
    }
    start::start()
}

/// Opens a window on `places` and blocks until it is closed. Later launches come to it when it
/// has their `listener`.
fn window(
    around: Surroundings,
    places: &[PathBuf],
    listener: Option<Listener>,
) -> Result<(), String> {
    let mut app = App::open(around, places);
    app.stand_by(listener);
    app.greet();
    let placed = app.placed;
    let ground = app.first_ground();
    let known = Rc::clone(&app.requests.window);
    let mut window = dressed(Window::new(spec(App::begin)).with_state(app));
    if let Some(ground) = ground {
        window = window.transparent(true).window_backdrop(ground);
    }
    // Nothing else sets it.
    let _ = known.set(window.handle());
    // The session ends, or somebody ends Maia. Nobody is asked anything then.
    let handle = window.handle();
    signals::install(move || handle.quit());
    rune::try_run_windows_with_args(RunOptions::default(), [], move |displays| {
        let screens: Vec<Screen> = displays.iter().filter_map(Screen::of).collect();
        if let Some(placed) = placed.opening(&screens) {
            window = window.window_placement(placed);
        }
        [WindowSpec::from_app("maia", window)]
    })
}

fn spec(begin: fn() -> App) -> AppSpec<App> {
    AppSpec::<App> {
        min_size: Some(LEAST),
        setup: Some(|app: &mut App, waker: Waker| app.engines.bell.hang(waker)),
        poll: Some(App::poll),
        // Letters they do not have come from the system.
        fonts: &[
            include_bytes!("../../../assets/fonts/GoogleSansFlex.ttf"),
            include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
        ],
        families: dress::FAMILIES,
        #[cfg(feature = "pictures")]
        scenes: scenes::ALL,
        ..AppSpec::new("Maia", SIZE, begin, view::view)
    }
}

fn dressed(app: Window<App>) -> Window<App> {
    let app = if can::OPENED_BY_EVENT {
        app.on_open_files(|app, paths, _| app.asked_by_event(paths.to_vec()))
    } else {
        app
    };
    // Only a program that has the style of macOS in it draws glass
    let app = if maia_ui::glass::DRAWN {
        app.effect_compositor(maia_ui::glass::Painting::default())
    } else {
        app
    };
    chrome::menus(app)
        .app_id(ID)
        .titlebar(chrome::titlebar())
        .on_key_capture(input::key)
        .on_modifiers(|app, mods, tx| {
            if !app.keys_held(mods, tx) {
                terminal::held(app, mods, tx);
            }
        })
        .on_ime(terminal::composed)
        .on_quit_request(|app, _| app.may_quit())
        .on_quit(|app, _| {
            app.finish();
            maia_base::tool::leave();
        })
        .on_placement(|app, at, _| {
            app.placed_at(&at);
            false
        })
}

impl App {
    /// The window that pictures are made in.
    fn begin() -> Self {
        let mut app = Self::open(Surroundings::real(), &[]);
        app.keep.leave_nothing();
        #[cfg(feature = "pictures")]
        scenes::manner::as_asked(&mut app);
        app
    }
}
