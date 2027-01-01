use std::rc::Rc;

use super::*;
use crate::places::volumes::{On, Volume};

/// The words at the foot of the panel in front.
fn foot(stage: &Stage) -> String {
    let within = format!("foot%2F{}/", stage.window.state.panels.active());
    let all = stage.window.elements();
    let mut words = all
        .into_iter()
        .filter(|el| !el.exiting && el.path.contains(&within));
    words.find_map(|el| el.text).unwrap_or_default()
}

fn files() -> Stage {
    Stage::new(&[
        "one/a.txt",
        "one/deep/b.png",
        "two/",
        "c.txt",
        "d.rs",
        ".dot",
    ])
}

#[test]
fn the_foot_says_when_folders_or_files_are_not_listed() {
    let mut stage = files();
    stage.app().settings.folder_sizes = false;
    stage.app().settings_changed();
    // What was asked for before that still comes.
    stage.rest();
    // What the folders take is not known then, or no longer when something changes.
    let inside = ["one", "two"].map(|folder| stage.path(folder));
    for folder in inside {
        stage.app().engines.totals.forget(&folder);
    }
    stage.rest();
    let words = "2 folders, 2 files · 9 B in files · 1 hidden";
    assert_eq!(foot(&stage), words);
    stage.app().settings.show_hidden = true;
    stage.app().settings_changed();
    let turn = |stage: &mut Stage, folders: bool, files: bool| {
        let tab = stage.app().tab_mut();
        (tab.settings.show_folders, tab.settings.show_files) = (folders, files);
        tab.refresh();
        stage.rest();
        foot(stage)
    };
    assert_eq!(
        turn(&mut stage, false, true),
        "3 files · 13 B · folders hidden"
    );
    assert_eq!(turn(&mut stage, true, false), "2 folders · files hidden");
    assert_eq!(
        turn(&mut stage, true, true),
        "2 folders, 3 files · 13 B in files"
    );
}

#[test]
fn the_room_left_is_never_cut_off() {
    let mut stage = files();
    let wide = |stage: &Stage| {
        let all = stage.window.elements();
        let mut texts = all.iter().filter(|el| !el.exiting);
        let free = texts.rfind(|el| el.text.as_deref() == Some("123 GB free"));
        free.expect("the room is told").rect[2]
    };
    stage.app().sidebar.volumes = vec![Volume {
        name: "Disk".into(),
        path: stage.path(""),
        room: Some([500_000_000_000, 123_000_000_000]),
        system: "ext4".into(),
        on: On::Disk,
        drive: None,
    }];
    stage.rest();
    let whole = wide(&stage);
    for _ in 0..3 {
        stage.run(Command::SplitRight);
        assert_eq!(wide(&stage), whole);
    }
}

/// Folders count with all that is in them, once that is known.
#[test]
fn the_foot_says_what_folders_and_files_take() {
    let mut stage = files();
    // Whatever drive this is on.
    let settings = &mut stage.app().settings;
    (
        settings.sizes_ssd,
        settings.sizes_hdd,
        settings.sizes_network,
    ) = (true, true, true);
    stage.app().settings_changed();
    let all = |stage: &Stage| foot(stage) == "2 folders, 2 files · 32 B · 1 hidden";
    stage.comes_to("the size of all", |stage| all(stage));
    stage.select(&["one", "d.rs"]);
    stage.rest();
    assert_eq!(foot(&stage), "2 of 4 selected · 27 B");
    // A file that is chosen with its folder counts once.
    stage.app().set_zoom(0.1);
    stage.rest();
    stage.select(&["one"]);
    stage.press("right");
    stage.press("ctrl a");
    stage.rest();
    assert_eq!(foot(&stage), "6 of 6 selected · 32 B");
    stage.select(&["two"]);
    stage.rest();
    assert_eq!(foot(&stage), "1 of 6 selected");
}

/// The most folders that the foot asks for: only the sum asked for last is kept.
const AS_THE_FOOT: usize = 200;

/// The foot is written with every picture, and a million files may be chosen.
#[test]
fn what_is_chosen_is_added_up_again_only_when_it_is_something_else() {
    let mut stage = files();
    stage.app().settings.folder_sizes = false;
    stage.app().settings_changed();
    stage.select(&["c.txt", "d.rs"]);
    stage.rest();
    // A system can say late that files were made. The folder is read again then, and they are added up
    // again.
    stage.comes_to("nothing is read meanwhile", |stage| {
        let of = |stage: &mut Stage| {
            let tab = stage.app().tab();
            ((tab.version, tab.reads()), tab.added(AS_THE_FOOT))
        };
        let (before, sum) = of(stage);
        stage.rest();
        let (after, next) = of(stage);
        assert_eq!(Rc::ptr_eq(&sum, &next), before == after);
        before == after
    });
    let first = stage.app().tab().added(AS_THE_FOOT);
    let words = foot(&stage);
    // One of them grows, and the choice stays the same.
    std::fs::write(stage.path("d.rs"), "x".repeat(1000)).unwrap();
    stage.run(Command::Refresh);
    stage.comes_to("the new size", |stage| foot(stage) != words);
    let grown = stage.app().tab().added(AS_THE_FOOT);
    assert_eq!(grown.files - first.files, 1000 - "d.rs".len() as u64);
    for (names, sum) in [
        (&["c.txt"][..], 5),
        (&["d.rs"], 1000),
        (&["c.txt", "d.rs"], 1005),
    ] {
        stage.select(names);
        assert_eq!(stage.app().tab().added(AS_THE_FOOT).files, sum, "{names:?}");
    }
}

#[test]
fn a_list_of_all_folders_says_how_long_it_took_and_where_it_ended() {
    let mut stage = files();
    stage.run(Command::ToggleFlatten);
    let words = foot(&stage);
    let (what, time) = words.split_once(" · read in ").unwrap();
    assert!(
        what.starts_with("4 files · ") && !what.contains("filtered"),
        "{words}"
    );
    let seconds: f64 = time.strip_suffix(" s").unwrap().parse().unwrap();
    assert!((0.01..60.0).contains(&seconds), "{words}");
    stage.app().tab_mut().more = true;
    stage.window.update(|_, _| ());
    stage.rest();
    assert!(foot(&stage).starts_with("4 files of the first 4,000,000 items · "));
    stage.run(Command::ToggleFlatten);
    assert!(!foot(&stage).contains("read in"));
}

#[test]
fn a_ring_shows_the_kinds_of_things_and_names_them() {
    let mut stage = files();
    let kinds = |stage: &Stage| stage.labels("img").pop().unwrap_or_default();
    assert_eq!(kinds(&stage), "Folders 50%, Code 25%, Text 25%");
    let all = stage.window.elements();
    let ring = all.iter().find(|el| el.key.as_deref() == Some("kinds"));
    assert_eq!(
        ring.unwrap().help.as_deref(),
        Some("Folders 50%\nCode 25%\nText 25%")
    );
    // It follows what is listed, and is gone where there is nothing to say or no room.
    stage.app().tab_mut().set_filter("txt");
    stage.rest();
    assert_eq!(kinds(&stage), "Text 100%");
    stage.run(Command::Computer);
    assert_eq!(kinds(&stage), "");
    let mut narrow = Stage::sized((400.0, 600.0), &["a.txt"]);
    narrow.app().sidebar.open = false;
    narrow.rest();
    assert_eq!(kinds(&narrow), "");
}
