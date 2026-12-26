//! What lists do besides standing still: filtered by type, wide, unfolded, long.

use maia_fs::look::{Column, SortKey};

use super::Scene;
use crate::app::App;
use crate::list::STOPS;
use crate::tab::{Glance, Moment};

pub(super) const ALL: &[Scene] = &[
    ("list-kinds", kinds),
    ("list-files", files),
    ("list-long", long),
    ("list-long-dark", long_dark),
    ("list-unfolded", unfolded),
    ("list-wide", wide),
    ("list-wide-dark", wide_dark),
    ("list-away", away),
    ("list-away-dark", |app| {
        app.desktop_is(true);
        away(app);
    }),
];

/// A folder of many kinds of things, a few of each.
fn mixed(app: &mut App) {
    let names = [
        "Letters/",
        "Trip/",
        "Old/",
        "beach.jpg",
        "hills.png",
        "lake.webp",
        "film.mkv",
        "song.flac",
        "notes.txt",
        "todo.md",
        "budget.ods",
        "plan.pdf",
        "main.rs",
        "backup.tar.gz",
    ];
    made(app, "mixed", &names.map(str::to_owned));
}

/// Goes to a folder of its own with these in it; a name that ends in "/" is a folder.
fn made(app: &mut App, name: &str, names: &[String]) {
    let folder = app.engines.around.cache.join("samples").join(name);
    for name in names {
        let path = folder.join(name);
        let above = if name.ends_with('/') {
            Some(&*path)
        } else {
            path.parent()
        };
        if above.is_none_or(|above| std::fs::create_dir_all(above).is_err()) {
            return;
        }
        if !name.ends_with('/') && std::fs::write(&path, name).is_err() {
            return;
        }
    }
    app.go(app.panels.active(), Moment::new(folder));
    app.settle();
}

fn kinds(app: &mut App) {
    mixed(app);
}

/// Without folders, and of some types only.
fn files(app: &mut App) {
    mixed(app);
    let tab = app.tab_mut();
    tab.settings.show_folders = false;
    tab.settings.only_types = vec![
        "JPEG image".into(),
        "PNG image".into(),
        "PDF document".into(),
    ];
    tab.refresh();
    app.settle();
}

/// More columns than there is room for, moved half of the way.
fn wide(app: &mut App) {
    mixed(app);
    let tab = app.tab_mut();
    for column in [
        Column::Created,
        Column::Accessed,
        Column::Permissions,
        Column::Extension,
    ] {
        tab.settings.columns.push((column, column.starting_width()));
    }
    tab.across.snap([-120.0, 0.0]);
    tab.glance = Some(Glance::To(0.0));
    tab.refresh();
    app.settle();
}

fn wide_dark(app: &mut App) {
    app.desktop_is(true);
    wide(app);
}

/// A tree with everything in it open.
fn unfolded(app: &mut App) {
    let names = [
        "Trip/Maps/north.svg",
        "Trip/Maps/south.svg",
        "Trip/Photos/beach.jpg",
        "Trip/plan.md",
        "Work/2025/Letters/bank.txt",
        "Work/2025/budget.ods",
        "Work/2026/",
        "todo.md",
    ];
    made(app, "unfolded", &names.map(str::to_owned));
    app.set_zoom(STOPS[1]);
    let path = app.tab().path.clone();
    app.unfold_all(app.panels.active(), &path, true);
    app.settle();
}

/// Files of eight years, the newest first.
fn long(app: &mut App) {
    /// Days between one and the next.
    const APART: u64 = 14;
    let names: Vec<String> = (1..=220).map(|at| format!("Page {at:03}.txt")).collect();
    made(app, "long", &names);
    let folder = app.tab().path.clone();
    // The end of March 2026.
    let last = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_774_900_000);
    for (at, name) in (0..).zip(&names) {
        let at = last - std::time::Duration::from_secs(at * APART * 86_400);
        let file = std::fs::File::options()
            .append(true)
            .open(folder.join(name));
        if file.and_then(|file| file.set_modified(at)).is_err() {
            return;
        }
    }
    let (rules, shop) = (app.rules.clone(), app.engines.shop.clone());
    let tab = app.tab_mut();
    tab.sort_by(SortKey::Modified, Some(true));
    tab.read_again(&rules, &shop);
    app.settle();
}

fn long_dark(app: &mut App) {
    app.desktop_is(true);
    long(app);
}

/// A pinned tab of a drive that is not connected.
fn away(app: &mut App) {
    let at = app.engines.around.folders.home.join("Drive/Photos");
    let id = app.panels.active();
    app.tab_mut().pinned = true;
    app.go(id, Moment::new(at));
}
