//! States of the searches for pictures and tests.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use maia_base::{mounts, time};
use maia_find::disks::{self, Day};
use maia_find::holders::{Hold, Holders, How, Port, Process, Row, What};
use maia_find::meaning::{Local, Phase};
use maia_find::versions::Versions;
use maia_fs::smart::SmartFolder;

use super::builds::Builds;
use super::duplicates::Sheets;
use super::space::{self, SpaceUsed};
use super::{
    builds, code, demo, duplicates, everywhere, holders, matching, projects, quick, smart, tasks,
    tidy, types, versions,
};
use crate::app::App;
use crate::scenes::Scene;
use crate::tab::Moment;

/// How long a scene waits for a search.
const LONG: Duration = Duration::from_secs(8);
const GB: u64 = 1_000_000_000;

/// Every scene of finding things.
pub const ALL: &[Scene] = &[
    ("find-everywhere", |app| {
        let home = at_home(app, "");
        for name in [
            "Documents/Harbor plan.md",
            "Pictures/IMG_2042.png",
            "Projects/harbor/src/lamp.rs",
        ] {
            app.saved.note_recent(&home.join(name));
        }
        everywhere::open_with(app, "");
    }),
    ("find-everywhere-names", |app| {
        at_home(app, "");
        everywhere::open_with(app, "harbor");
    }),
    ("find-everywhere-none", |app| {
        at_home(app, "");
        everywhere::open_with(app, "zeppelin");
    }),
    ("find-everywhere-meaning", |app| {
        at_home(app, "");
        by_meaning(app);
        everywhere::open_with(app, "money for oil");
    }),
    ("find-everywhere-off", |app| {
        at_home(app, "");
        // Nothing listens at the first port.
        app.find.ollama = Some(Local::at(1));
        app.settings.semantic_search = true;
        app.settings_changed();
        everywhere::open_with(app, "");
    }),
    ("find-quick", |app| {
        at_home(app, "Projects/harbor");
        quick::open_with(app, "la");
    }),
    ("find-code", |app| {
        at_home(app, "Projects/harbor");
        code::open_with(app, query("lamp", false), true);
    }),
    ("find-todos", |app| {
        at_home(app, "Projects/harbor");
        code::open(app, true);
    }),
    ("find-code-wrong", |app| {
        at_home(app, "Projects/harbor");
        code::open_with(app, query("lamp(", true), true);
    }),
    ("find-projects", |app| {
        let home = at_home(app, "Projects");
        for name in ["harbor", "observatory"] {
            let root = home.join("Projects").join(name);
            maia_config::visits::note(&mut app.saved.visits, &root, time::now().unsigned_abs());
        }
        projects::open(app);
    }),
    ("find-tasks", |app| {
        at_home(app, "Projects/harbor");
        tasks::open(app);
    }),
    ("find-matching", |app| {
        at_home(app, "Documents");
        matching::open_with(app, "*.{md,csv}");
    }),
    ("find-types", |app| {
        at_home(app, "Downloads");
        let all = maia_fs::view::types(&app.tab().ask(&app.rules));
        let some = all.into_iter().take(2).map(|(name, ..)| name);
        app.tab_mut().settings.only_types = some.collect();
        app.tab_mut().refresh();
        app.settle();
        types::open(app);
    }),
    ("find-smart-new", |app| {
        at_home(app, "Documents");
        app.tab_mut().set_filter("size>10M modified<30d");
        app.settle();
        smart::save(app);
    }),
    ("find-smart", |app| {
        let home = at_home(app, "");
        let smart = SmartFolder {
            id: 1,
            name: "Large and new".into(),
            root: home,
            query: "size>100M modified<30d".into(),
            ..SmartFolder::default()
        };
        app.saved.smart = vec![smart.clone()];
        app.saved.tags = vec!["Red".into(), "harbor".into()];
        let id = app.panels.active();
        app.open_smart(id, smart);
        app.settle();
    }),
    ("find-timeline", |app| {
        at_home(app, "");
        app.go_timeline();
        app.settle();
    }),
    ("find-inside", |app| {
        at_home(app, "Projects/harbor");
        let (rules, shop) = (app.rules.clone(), app.engines.shop.clone());
        app.tab_mut().search_contents(true);
        app.tab_mut().set_filter("lamp");
        let tab = app.tab_mut();
        until(|| {
            tab.poll_inside(&rules, &shop);
            !tab.is_busy()
        });
        app.settle();
    }),
    ("find-filter", |app| {
        at_home(app, "Downloads");
        app.tab_mut().set_filter("size>1M -iso");
        app.settle();
    }),
    ("find-filter-wrong", |app| {
        at_home(app, "Documents");
        app.tab_mut().set_filter("ext:md /plan(/");
        app.settle();
    }),
    ("find-duplicates", |app| {
        let home = at_home(app, "");
        duplicates::open(app, home);
        Sheets::ready(app, false);
    }),
    ("find-duplicates-ask", |app| {
        let home = at_home(app, "");
        duplicates::open(app, home);
        Sheets::ready(app, true);
    }),
    ("find-builds", |app| {
        let home = at_home(app, "");
        builds::open(app, home);
        Builds::ready(app, false);
    }),
    ("find-builds-ask", |app| {
        let home = at_home(app, "");
        builds::open(app, home);
        Builds::ready(app, true);
    }),
    ("find-space", |app| {
        let home = at_home(app, "");
        space::open(app, home);
        SpaceUsed::ready(app, space::Shown::Contents);
    }),
    ("find-space-grew", |app| {
        let home = at_home(app, "");
        let sizes = [
            ("Videos", 2_100_000_000),
            ("Downloads", 2_950_000_000),
            ("Pictures", 388_000_000),
            ("Projects", 90_000_000),
            ("Music", 219_000_000),
        ];
        let then = time::now() - 7 * 86_400;
        let before = maia_find::growth::Reading {
            day: time::local_day(then),
            at: then,
            folder: home.clone(),
            sizes: sizes.map(|(name, size)| (name.into(), size)).into(),
        };
        let kept = maia_find::growth::note(&app.engines.around.state.join("growth"), &before);
        if kept.is_ok() {
            space::open(app, home);
            SpaceUsed::ready(app, space::Shown::Contents);
        }
    }),
    ("find-space-ask", |app| {
        let home = at_home(app, "");
        space::open(app, home);
        SpaceUsed::ready(app, space::Shown::Contents);
        SpaceUsed::asked(app);
    }),
    ("find-space-map", |app| {
        let home = at_home(app, "");
        space::open(app, home);
        SpaceUsed::ready(app, space::Shown::Map);
    }),
    ("find-free", |app| {
        free(app);
    }),
    ("find-free-ask", |app| {
        free(app);
        SpaceUsed::asked(app);
    }),
    ("find-versions", |app| {
        let home = at_home(app, "Documents/Letters");
        if let Ok((file, table)) = demo::snapshots(&home) {
            let wake = app.engines.bell.wake();
            let found = Versions::start(file.clone(), move || mounts::written(&table), wake);
            versions::show(app, found, file);
        }
    }),
    ("find-holders", |app| {
        let home = at_home(app, "Videos");
        let paths = vec![home.join("Videos")];
        let rows = ["mpv", "ffmpeg", "bash"].into_iter().zip([
            (How::Open, "Storm at the pier.mkv"),
            (How::Open, "Launch day.mp4"),
            (How::Inside, ""),
        ]);
        let rows = rows.enumerate().map(|(at, (name, (how, below)))| Row {
            process: Some(process(4_100 + 217 * at, name, at < 2)),
            hold: Some(Hold {
                how,
                path: home.join("Videos").join(below),
                below: below.into(),
            }),
            port: None,
        });
        let known = Holders::known(What::Paths(paths), rows.collect());
        holders::show(app, known, "~/Videos".into(), false);
    }),
    ("find-ports", |app| {
        at_home(app, "");
        let port = |address, number, mine: bool| {
            Some(Port {
                tcp: true,
                address,
                number,
                owner: (!mine).then(|| "root".into()),
            })
        };
        let (any, own) = (Ipv6Addr::UNSPECIFIED.into(), Ipv4Addr::LOCALHOST.into());
        let row = |process, port| Row {
            process,
            hold: None,
            port,
        };
        let rows = vec![
            row(None, port(any, 22, false)),
            row(None, port(own, 631, false)),
            row(Some(process(9_120, "node", true)), port(own, 5173, true)),
            row(Some(process(9_377, "python3", true)), port(any, 8000, true)),
        ];
        let known = Holders::known(What::Ports, rows);
        holders::show(app, known, String::new(), true);
    }),
    ("find-tidy", |app| {
        at_home(app, "Downloads");
        tidy::open(app);
    }),
    ("find-dark", |app| {
        app.desktop_is(true);
        let home = at_home(app, "");
        space::open(app, home);
        SpaceUsed::ready(app, space::Shown::Contents);
    }),
];

/// Turns the search by meaning on, with a stand-in for its model, and waits until all is read.
fn by_meaning(app: &mut App) {
    app.find.ollama = demo::model::start();
    app.settings.semantic_search = true;
    app.settings_changed();
    until(|| {
        app.meaning()
            .is_some_and(|engine| engine.phase() == Phase::Ready)
    });
}

fn query(text: &str, regex: bool) -> maia_find::code::Query {
    maia_find::code::Query {
        text: text.into(),
        regex,
        ..Default::default()
    }
}

fn process(pid: usize, name: &str, mine: bool) -> Process {
    Process {
        pid: u32::try_from(pid).unwrap_or(0),
        start: 0,
        name: name.into(),
        is_mine: mine,
        owner: (!mine).then(|| "grace".into()),
    }
}

/// Moves into the made-up home folder and shows the folder `below` it.
fn at_home(app: &mut App, below: &str) -> PathBuf {
    let home = app.engines.around.state.join("scenes/find/ada");
    if !home.exists() {
        // What is missing is missing in the picture, where it is seen.
        let _ = demo::make(&home);
    }
    // The sidebar is still on its way to the places of the window's own home folder.
    app.settle();
    app.engines.around.folders.home.clone_from(&home);
    app.sidebar.look(&app.engines);
    let id = app.panels.active();
    app.go(id, Moment::new(home.join(below)));
    app.settle();
    home
}

/// A month of a disk that fills up, and what could go of it.
fn free(app: &mut App) {
    let home = at_home(app, "");
    let book = app.engines.around.state.join("disks");
    let today = time::local_day(time::now());
    let top = disks::top(&home);
    let (total, room) = mounts::space(&top).unwrap_or((500 * GB, 120 * GB));
    let used = total.saturating_sub(room);
    for back in (1..30).rev().filter(|back| back % 9 != 4) {
        let less = u64::try_from(back).unwrap_or(0) * total / 400;
        let day = Day {
            day: today - back,
            used: used.saturating_sub(less),
            total,
        };
        let _ = disks::note(&book, &top, day);
    }
    space::open_free_up(app);
    SpaceUsed::ready(app, space::Shown::FreeUp);
}

/// Asks again and again until it is so, for a few seconds at most.
pub(super) fn until(mut is: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !is() && begun.elapsed() < LONG {
        std::thread::sleep(Duration::from_millis(2));
    }
}
