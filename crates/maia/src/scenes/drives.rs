//! The page of the drives, and what is asked about them.

use std::sync::atomic::{AtomicUsize, Ordering};

use maia_base::tool::Tools;
use maia_desktop::drives::Act;
use maia_desktop::network::Login;
use maia_desktop::place::Kernel;

use super::{Scene, made_up};
use crate::app::App;
use crate::list::STOPS;
use crate::place;
use crate::places::drives::Way;
use crate::tab::Moment;

pub(super) const ALL: &[Scene] = &[
    ("view-computer", computer),
    ("view-computer-dark", computer_dark),
    ("view-computer-tiles", tiles),
    ("view-computer-tiles-dark", tiles_dark),
    ("view-unlock", unlock),
    ("view-format", format),
    ("view-format-dark", format_dark),
    ("view-side", side),
    ("view-side-dark", side_dark),
    ("view-side-filter", side_filter),
    ("view-connect", connect),
    ("view-connect-dark", connect_dark),
    ("view-connect-wrong", connect_wrong),
    ("view-connect-asks", connect_asks),
];

/// A window of a computer with made-up drives, on their page.
fn computer(app: &mut App) {
    // Tests draw several of these at once, and one must not run the programs that another writes.
    static DRAWN: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("maia-pictures-{}", std::process::id()));
    let folder = folder.join(DRAWN.fetch_add(1, Ordering::Relaxed).to_string());
    let (kernel, tools) = (folder.join("kernel"), folder.join("tools"));
    let made = made_up::drives(&kernel, &tools).and_then(|()| made_up::shares(&tools));
    if let Err(why) = made {
        app.notices.complain(why.to_string());
    }
    let around = crate::engines::Surroundings {
        kernel: Kernel::stand_in(&kernel),
        tools: Tools::stand_ins(&tools),
        ..app.engines.around.clone()
    };
    let dark = app.dark;
    *app = App::open(around, &[place::COMPUTER.into()]);
    app.desktop_is(dark);
    super::manner::as_asked(app);
    made_up::rooms(&app.engines.rooms);
    let id = app.panels.active();
    app.go(id, Moment::new(place::COMPUTER.into()));
    app.settle();
    app.sidebar.look(&app.engines);
    app.settle();
}

fn computer_dark(app: &mut App) {
    app.desktop_is(true);
    computer(app);
}

fn tiles(app: &mut App) {
    computer(app);
    app.set_zoom(STOPS[4]);
}

fn tiles_dark(app: &mut App) {
    computer_dark(app);
    app.set_zoom(STOPS[4]);
}

fn unlock(app: &mut App) {
    computer(app);
    app.drive_act("/dev/sdc1", &Act::Mount, None);
}

fn format(app: &mut App) {
    computer(app);
    app.ask_format("/dev/sdb1");
}

fn format_dark(app: &mut App) {
    computer_dark(app);
    app.ask_format("/dev/sdb1");
}

/// Everything the sidebar can have.
fn side(app: &mut App) {
    computer(app);
    let home = app.engines.around.folders.home.clone();
    app.saved.bookmarks = ["Projects/website", "Music", "Old laptop"]
        .map(|name| home.join(name))
        .to_vec();
    app.saved.sidebar_collapsed = vec!["recents".into()];
    app.saved.tags = vec!["Red".into(), "Green".into(), "travel".into()];
    app.connect("smb://nas/media".into(), guest(), Way::Here);
    app.settle();
}

fn guest() -> Login {
    Login {
        is_anonymous: true,
        ..Login::default()
    }
}

fn side_dark(app: &mut App) {
    app.desktop_is(true);
    side(app);
}

fn side_filter(app: &mut App) {
    side(app);
    app.soon(|app, tx| {
        app.filter_side(tx);
        app.type_over_side("mu", tx);
    });
}

fn connect(app: &mut App) {
    side(app);
    app.saved.servers = vec!["smb://nas/media".into(), "sftp://ada@studio".into()];
    app.soon(|app, tx| app.run(maia_config::Command::ConnectServer, tx));
}

fn connect_dark(app: &mut App) {
    app.desktop_is(true);
    connect(app);
}

/// A name and a password are asked for.
fn connect_wrong(app: &mut App) {
    computer(app);
    app.connect("smb://nas/films".into(), Login::default(), Way::Here);
}

fn connect_asks(app: &mut App) {
    computer(app);
    app.connect("sftp://studio".into(), Login::default(), Way::Here);
}
