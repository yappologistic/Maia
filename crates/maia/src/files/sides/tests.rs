use std::fs;
use std::time::{Duration, SystemTime};

use maia_base::the_bin;
use maia_config::Command;

use crate::files::common::GONE_FOR_GOOD;
use crate::tab::Moment;
use crate::tests::Stage;

fn written(stage: &Stage, name: &str, text: &str, hours_ago: u64) {
    let path = stage.path(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    let at = SystemTime::now() - Duration::from_secs(3_600 * hours_ago);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(at).unwrap();
}

/// `here` in front and `there` in the other panel.
fn stage() -> Stage {
    filled(Stage::new(&[]))
}

fn filled(mut stage: Stage) -> Stage {
    written(&stage, "here/new.txt", "new", 1);
    written(&stage, "here/changed.txt", "later", 1);
    written(&stage, "there/changed.txt", "before", 9);
    written(&stage, "here/same.txt", "same", 5);
    written(&stage, "there/same.txt", "same", 5);
    written(&stage, "there/gone.txt", "gone", 5);
    written(&stage, "here/deep/a/x.txt", "x", 1);
    written(&stage, "there/deep/a/y.txt", "y", 1);
    written(&stage, "here/alike/z.txt", "z", 5);
    written(&stage, "there/alike/z.txt", "z", 5);
    stage.run(Command::SplitRight);
    go(&mut stage, "there");
    stage.run(Command::FocusNextPanel);
    go(&mut stage, "here");
    stage
}

fn go(stage: &mut Stage, name: &str) {
    let to = stage.path(name);
    stage.window.update(move |app, _| {
        let panel = app.panels.active();
        app.go(panel, Moment::new(to));
    });
    stage.rest();
}

fn compare(stage: &mut Stage, command: Command) {
    stage.run(command);
    for _ in 0..2_000 {
        stage.window.frame(1.0 / 60.0);
        if stage.app().compared() {
            return stage.rest();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("comparing never ends");
}

#[test]
fn what_only_one_side_has_is_marked_and_counted() {
    let mut stage = stage();
    assert_eq!(stage.app().is_on(Command::ComparePanels), Some(false));
    compare(&mut stage, Command::ComparePanels);
    assert!(
        stage.shows("3 different here, 3 in the other panel"),
        "{:?}",
        stage.app().notices.all()
    );
    let marks = stage.labels("img");
    for (mark, times) in [
        ("only here", 2),
        ("newer here", 1),
        ("of another size here", 1),
        ("with other things inside", 2),
    ] {
        let found = marks.iter().filter(|it| *it == mark).count();
        assert_eq!(found, times, "{mark}: {marks:?}");
    }
    assert_eq!(stage.app().is_on(Command::ComparePanels), Some(true));
    stage.run(Command::ComparePanels);
    assert!(!stage.app().compares_panels());
}

#[test]
fn marks_follow_the_disk_and_end_when_a_panel_goes_elsewhere() {
    let mut stage = stage();
    compare(&mut stage, Command::ComparePanels);
    fs::remove_file(stage.path("here/new.txt")).unwrap();
    compare(&mut stage, Command::Refresh);
    let only = |stage: &Stage| {
        let marks = stage.labels("img");
        marks.iter().filter(|it| *it == "only here").count()
    };
    assert_eq!(only(&stage), 1);
    go(&mut stage, "here/deep");
    assert!(!stage.app().compares_panels());
}

#[test]
fn what_differs_is_chosen() {
    let mut stage = stage();
    compare(&mut stage, Command::SelectDifferences);
    let chosen = stage.app().tab().targets();
    let mut names: Vec<String> = chosen
        .iter()
        .map(|path| super::super::common::name(path))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["changed.txt", "deep", "new.txt"]);
}

#[test]
fn a_sync_says_what_it_does_does_it_and_is_undone() {
    let mut stage = stage();
    stage.run(Command::SyncPanels);
    assert!(stage.shows("2 new items are copied there"));
    assert!(stage.shows("1 newer file replaces the one there"));
    assert!(!stage.shows(concat!("To ", the_bin!())));
    stage.click("sync/yes");
    let read = |stage: &Stage, name: &str| fs::read_to_string(stage.path(name)).unwrap();
    assert_eq!(read(&stage, "there/new.txt"), "new");
    assert_eq!(read(&stage, "there/changed.txt"), "later");
    assert!(stage.is("there/deep/a/x.txt") && stage.is("there/deep/a/y.txt"));
    assert!(stage.is("there/gone.txt"));
    stage.run(Command::Undo);
    assert_eq!(read(&stage, "there/changed.txt"), "before");
    assert!(!stage.is("there/new.txt") && !stage.is("there/deep/a/x.txt"));
}

#[test]
fn an_exact_copy_takes_away_what_is_only_there_when_that_was_asked_for() {
    let mut stage = stage();
    stage.run(Command::SyncPanels);
    stage.click("sync/mirror");
    stage.sees("gone.txt");
    assert!(stage.shows(concat!("To ", the_bin!())));
    stage.click("sync/yes");
    assert!(!stage.is("there/gone.txt") && !stage.is("there/deep/a/y.txt"));
    assert!(stage.is("here/new.txt"));
    stage.run(Command::Undo);
    assert!(stage.is("there/gone.txt") && stage.is("there/deep/a/y.txt"));
}

#[test]
fn a_file_that_differs_without_being_newer_is_not_called_the_same() {
    let mut stage = Stage::new(&[]);
    written(&stage, "here/film", "the whole film", 5);
    written(&stage, "there/film", "the who", 1);
    stage.run(Command::SplitRight);
    go(&mut stage, "there");
    stage.run(Command::FocusNextPanel);
    go(&mut stage, "here");
    stage.run(Command::SyncPanels);
    assert!(!stage.shows("Everything is there already."));
    assert!(stage.shows("1 file differs, but is not newer here, and is left as it is"));
}

#[test]
fn folders_that_cannot_be_compared_are_not() {
    let mut stage = stage();
    go(&mut stage, "there");
    stage.run(Command::SyncPanels);
    assert!(stage.shows("Both panels show the same folder"));
    go(&mut stage, "there/deep");
    stage.run(Command::SyncPanels);
    assert!(stage.shows("One of these folders is inside the other"));
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn a_sync_without_a_trash_says_that_what_it_replaces_is_gone() {
    let mut stage = filled(Stage::without_trash(&[]));
    stage.run(Command::SyncPanels);
    assert!(stage.shows("1 newer file replaces the one there"));
    assert!(stage.shows(GONE_FOR_GOOD));
    // It could not go to the trash either.
    assert!(!stage.shows("only there to"));
    stage.click("sync/yes");
    stage.rest();
    let now = |name: &str| fs::read_to_string(stage.path(name)).unwrap();
    assert_eq!(now("there/changed.txt"), "later");
    assert_eq!(now("there/gone.txt"), "gone");
}
