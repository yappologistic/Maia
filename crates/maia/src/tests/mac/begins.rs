//! How the style of macOS begins where nobody chose anything: as Finder does. What was chosen for
//! the other looks stays, and so does a choice made with the style on.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::can;
use maia_base::time::Room;
use maia_config::Command;
use maia_desktop::appearance::Scheme;
use maia_desktop::drives::Drive;
use maia_desktop::mime::Shape;
use maia_fs::facts::Facts;

use super::{Stage, styled};
use crate::list::cells::room_for_date;
use crate::manner;
use crate::places::volumes::{On, Volume};
use crate::scenes::manner::put_on_mac;

const FILES: [&str; 4] = ["a.txt", "b/in.txt", "c.txt", "d/in.txt"];

/// Whether folders are added up by what works that out, on a drive where it is quick.
fn is_added_up(stage: &mut Stage) -> bool {
    let settings = Arc::clone(&*maia_base::work::lock(
        &stage.app().engines.knowledge.settings,
    ));
    settings.folder_sizes
}

/// The disk of the system, which its owner calls `label`.
fn disk(label: &str) -> Volume {
    Volume {
        name: "System".into(),
        path: "/".into(),
        room: None,
        system: "APFS".into(),
        on: On::System,
        drive: Some(Drive {
            label: label.into(),
            mounts: vec![PathBuf::from("/")],
            ..Drive::default()
        }),
    }
}

#[test]
fn folders_are_among_the_files_until_somebody_chooses() {
    let mut stage = styled((900.0, 560.0), &FILES);
    assert_eq!(stage.names(), ["a.txt", "b", "c.txt", "d"]);
    assert!(
        stage.app().settings.folders_first,
        "the other looks keep it"
    );
    stage.run(Command::ToggleFoldersFirst);
    stage.rest();
    assert_eq!(stage.names(), ["b", "d", "a.txt", "c.txt"]);
    assert!(stage.app().settings.mac_folders_first);
    stage.app().settings.mac_style = false;
    stage.app().settings_changed();
    stage.rest();
    assert_eq!(stage.names(), ["b", "d", "a.txt", "c.txt"]);
    stage.run(Command::ToggleFoldersFirst);
    let settings = &stage.app().settings;
    assert!(!settings.folders_first && settings.mac_folders_first);
}

#[test]
fn folders_are_not_added_up_until_somebody_chooses() {
    let mut stage = Stage::sized((900.0, 560.0), &FILES);
    assert!(is_added_up(&mut stage));
    let mut stage = styled((900.0, 560.0), &FILES);
    assert!(!is_added_up(&mut stage), "nothing is read for it either");
    assert!(stage.app().settings.folder_sizes, "the other looks keep it");
    manner::set_adds_up(&mut stage.app().settings, true);
    stage.app().settings_changed();
    assert!(is_added_up(&mut stage));
}

/// What was counted before the style came, or for something else, is in no list of Finder.
#[test]
fn a_size_that_was_counted_for_another_reason_is_not_in_the_list() {
    let mut stage = Stage::sized((900.0, 560.0), &["b/seven.txt"]);
    let folder = stage.path("b");
    stage.app().engines.totals.want(&folder);
    let size = |stage: &mut Stage| stage.app().engines.knowledge.total_by_now(&folder);
    stage.comes_to("its size", |stage| {
        stage
            .window
            .state
            .engines
            .knowledge
            .total_by_now(&folder)
            .is_some()
    });
    put_on_mac(stage.app(), Scheme::Light, false);
    stage.rest();
    assert_eq!(size(&mut stage), None);
    assert!(stage.shows("--"));
    // The drive of a test may be of any kind.
    let settings = &mut stage.app().settings;
    (settings.sizes_hdd, settings.sizes_network) = (true, true);
    manner::set_adds_up(settings, true);
    stage.app().settings_changed();
    stage.rest();
    assert!(size(&mut stage).is_some(), "it was chosen");
    stage.comes_to("the size in the list", |stage| !stage.shows("--"));
    // Sizes that an archive says of its folders were not counted.
    manner::set_adds_up(&mut stage.app().settings, false);
    stage.app().settings_changed();
    let (inside, total) = (stage.path("a.zip/in"), maia_fs::stats::Total::default());
    let known = stage.app().engines.totals.known();
    known.told(vec![(inside.clone(), total)]);
    let knowledge = &stage.app().engines.knowledge;
    assert_eq!(knowledge.total_by_now(&inside), Some(total));
    assert_eq!(size(&mut stage), None);
}

#[test]
fn the_disk_of_the_system_has_its_own_name() {
    let mut stage = Stage::sized((900.0, 560.0), &FILES);
    let top = Path::new("/");
    stage.app().sidebar.volumes = vec![disk("Trip")];
    stage.app().settings_changed();
    assert_eq!(stage.app().sidebar.volumes[0].name, "System");
    assert_eq!(stage.app().name_of_path(top), "/");
    put_on_mac(stage.app(), Scheme::Light, false);
    assert_eq!(stage.app().sidebar.volumes[0].name, "Trip");
    assert_eq!(stage.app().name_of_path(top), "Trip");
    stage.app().sidebar.volumes = vec![disk("  ")];
    stage.app().settings_changed();
    let name = stage.app().sidebar.volumes[0].name.clone();
    assert_eq!(name, "System", "one without a name is called what it is");
    stage.app().settings.mac_style = false;
    stage.app().sidebar.volumes = vec![disk("Trip")];
    stage.app().settings_changed();
    assert_eq!(stage.app().sidebar.volumes[0].name, "System");
}

#[test]
fn the_path_begins_with_the_name_of_the_disk() {
    // On Windows no folder is above all: every drive has a tree of its own, below the computer.
    if can::WINDOWS_STYLE {
        return;
    }
    let mut stage = styled((1800.0, 700.0), &FILES);
    let turn = |stage: &mut Stage, on| {
        let app = stage.app();
        app.settings.mac_style = on;
        app.settings.compact_paths = false;
        app.sidebar.open = false;
        app.sidebar.volumes = vec![disk("Trip")];
        app.settings_changed();
        stage.rest();
        [stage.shows("Trip"), stage.shows("/")]
    };
    assert_eq!(turn(&mut stage, true), [true, false]);
    assert_eq!(turn(&mut stage, false), [false, true]);
}

/// Finder of macOS 26, its column made wider point by point.
#[test]
fn dates_are_shortened_at_the_widths_of_finder() {
    let mut stage = styled((900.0, 560.0), &FILES);
    let at = |stage: &mut Stage, wide| room_for_date(&stage.app().look, wide);
    let all = [135.0, 136.0, 170.0, 171.0].map(|wide| at(&mut stage, wide));
    assert_eq!(all, [Room::Day, Room::Narrow, Room::Narrow, Room::Wide]);
}

/// What macOS itself says is in `maia-base`; here it is told what that is.
#[test]
fn files_are_called_what_macos_calls_them_while_the_style_is_on() {
    const NAMES: [&str; 5] = ["a.DOCX", "b.rs", "c.nobodys", "d", "e.app/in"];
    const OWN: [&str; 5] = ["Document", "Rust source", "NOBODYS File", "File", "Folder"];
    const SYSTEMS: [&str; 5] = [
        "Word 2007",
        "Rust source",
        "Document",
        "Document",
        "Application",
    ];
    let mut stage = styled((900.0, 560.0), &NAMES);
    let kinds = &stage.app().engines.knowledge.kinds;
    for (ending, words) in [
        ("docx", "Word 2007"),
        ("", "Document"),
        ("app", "Application"),
    ] {
        kinds.learn(ending, words);
    }
    let called = |stage: &mut Stage, on| {
        stage.app().settings.mac_style = on;
        stage.app().settings_changed();
        stage.rest();
        let app = stage.app();
        let tab = app.tab();
        let all = NAMES.map(|name| {
            let name = name.split('/').next().unwrap_or_default();
            let mut items = (0..).map_while(|id| tab.item(id));
            let item = items.find(|item| item.text() == name);
            item.map(|item| app.engines.knowledge.short_type_name(&item))
        });
        all.map(|words| words.expect("it is in the folder"))
    };
    assert_eq!(called(&mut stage, true), SYSTEMS);
    assert!(stage.shows("Word 2007") && stage.shows("Application"));
    assert_eq!(called(&mut stage, false), OWN);
    assert!(!stage.shows("Word 2007"));
}

#[test]
fn a_list_has_the_short_kinds_that_finder_has_and_a_page_of_facts_the_whole() {
    let mut stage = styled((900.0, 560.0), &["a.txt", "b.pdf", "c.zip"]);
    let wide = [
        ("txt", "Plain Text Document", "Plain Text"),
        ("pdf", "PDF document", "PDF Document"),
        ("zip", "ZIP archive", "ZIP archive"),
    ];
    for (ending, words, _) in wide {
        stage.app().engines.knowledge.kinds.learn(ending, words);
    }
    stage.run(Command::ViewTree);
    stage.rest();
    for (ending, words, short) in wide {
        assert!(stage.shows(short), "{short}");
        assert!(words == short || !stage.shows(words), "{words}");
        let knowledge = &stage.app().engines.knowledge;
        let name = format!("x.{ending}");
        assert_eq!(knowledge.kind_of(&name, Shape::File, true), words);
    }
}

#[test]
fn the_sidebar_is_as_wide_as_in_finder_until_a_person_draws_it() {
    let mut stage = styled((900.0, 560.0), &["a.txt"]);
    stage.app().sidebar.volumes = vec![disk("")];
    stage.rest();
    assert_eq!(stage.app().sidebar.width, 168.0);
    assert!(stage.shows("Locations") && !stage.shows("Drives"));
    let wear = |stage: &mut Stage, on: bool| {
        stage.app().settings.mac_style = on;
        stage.app().settings_changed();
        stage.rest();
        stage.app().sidebar.width
    };
    assert_eq!(wear(&mut stage, false), 220.0);
    assert!(stage.shows("Drives") && !stage.shows("Locations"));
    stage.app().sidebar.set_width(300.0);
    assert_eq!(wear(&mut stage, true), 300.0);
}
