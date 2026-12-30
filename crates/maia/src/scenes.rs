//! States of the window for pictures and tests.

mod commands;
mod drives;
mod lists;
mod look;
pub mod made_up;
pub mod manner;
mod views;

use std::path::PathBuf;

use maia_fs::look::{GroupBy, SortKey};

use crate::app::App;
use crate::files::scenes as files;
use crate::find::scenes as find;
use crate::git::scenes as git;
use crate::list::STOPS;
use crate::panels::Edge;
use crate::place;
use crate::tab::{Moment, Reach, Step};

pub type Scene = (&'static str, fn(&mut App));

/// Every scene by its name.
pub const ALL: &[Scene] = &joined::<{ count(EACH) }>(EACH);

/// The scenes of each area.
const EACH: &[&[Scene]] = &[
    OWN,
    commands::ALL,
    drives::ALL,
    files::ALL,
    find::ALL,
    git::ALL,
    lists::ALL,
    manner::ALL,
    look::ALL,
    views::ALL,
];

#[expect(clippy::indexing_slicing, reason = "it runs while this is built")]
const fn count(each: &[&[Scene]]) -> usize {
    let (mut count, mut at) = (0, 0);
    while at < each.len() {
        count += each[at].len();
        at += 1;
    }
    count
}

#[expect(clippy::indexing_slicing, reason = "it runs while this is built")]
const fn joined<const N: usize>(each: &[&[Scene]]) -> [Scene; N] {
    let mut all: [Scene; N] = [("", |_| {}); N];
    let (mut at, mut list) = (0, 0);
    while list < each.len() {
        let mut one = 0;
        while one < each[list].len() {
            all[at] = each[list][one];
            at += 1;
            one += 1;
        }
        list += 1;
    }
    all
}

const OWN: &[Scene] = &[
    ("home", |app| go(app, "")),
    ("details", |app| {
        go(app, "Documents");
        app.tab_mut().step(Step::By(1), Reach::One);
        app.tab_mut().step(Step::By(3), Reach::Run);
    }),
    ("names-grouped", |app| {
        go(app, "Documents");
        app.set_zoom(STOPS[2]);
        app.tab_mut().group_by(GroupBy::Type);
        app.settle();
    }),
    ("grouped", |app| {
        go(app, "Documents");
        app.tab_mut().group_by(GroupBy::Type);
        app.settle();
    }),
    ("filter", |app| {
        go(app, "Documents");
        app.tab_mut().set_filter("t");
        app.settle();
    }),
    ("tree", |app| {
        go(app, "Projects");
        app.set_zoom(STOPS[1]);
        let folders: Vec<PathBuf> = app.tab().paths(app.tab().view.items.clone());
        for folder in folders {
            app.tab_mut().unfold(&folder, true);
        }
        app.settle();
    }),
    ("names", |app| {
        go(app, "Documents");
        app.set_zoom(STOPS[2]);
    }),
    ("tiles", |app| {
        go(app, "");
        app.set_zoom(STOPS[3]);
    }),
    ("tiles-large", |app| {
        go(app, "Pictures");
        app.set_zoom(STOPS[4]);
        app.tab_mut().step(Step::First, Reach::One);
    }),
    ("computer", |app| {
        let id = app.panels.active();
        app.go(id, Moment::new(place::COMPUTER.into()));
        app.settle();
    }),
    ("split", |app| {
        go(app, "Documents");
        let id = app.panels.active();
        let home = app.engines.around.folders.home.clone();
        app.split(id, Moment::new(home.join("Pictures")), Edge::Right);
        app.new_tab(id, Moment::new(home.join("Music")), false);
        app.settle();
        app.set_zoom(STOPS[3]);
    }),
    ("split-button", |app| {
        app.settings.split_button = true;
        go(app, "Documents");
    }),
    ("split-button-dark", |app| {
        app.settings.split_button = true;
        app.desktop_is(true);
        go(app, "Documents");
        let id = app.panels.active();
        let home = app.engines.around.folders.home.clone();
        app.split(id, Moment::new(home.join("Pictures")), Edge::Right);
        app.settle();
    }),
    ("flat", |app| {
        go(app, "Projects");
        let (rules, shop) = (app.rules.clone(), app.engines.shop.clone());
        app.tab_mut().set_flat(true, &rules, &shop);
        app.tab_mut().sort_by(SortKey::Modified, Some(true));
        app.settle();
    }),
    ("gone", |app| go(app, "Not There")),
    ("dark", |app| {
        app.desktop_is(true);
        go(app, "");
    }),
];

/// Goes to a folder below the home folder and waits for it.
pub fn go(app: &mut App, below: &str) {
    let id = app.panels.active();
    let home = app.engines.around.folders.home.clone();
    app.go(
        id,
        Moment::new(if below.is_empty() {
            home
        } else {
            home.join(below)
        }),
    );
    app.settle();
}
