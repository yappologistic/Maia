use maia_config::Command;

use super::*;
use crate::tab::Moment;
use crate::tests::Stage;

fn go(stage: &mut Stage, folder: &str) {
    let (panel, folder) = (stage.app().panels.active(), stage.path(folder));
    stage
        .window
        .update(move |app, _| app.go(panel, Moment::new(folder)));
    stage.rest();
}

#[test]
fn sets_copied_before_are_pasted_from_the_list() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt", "into/"]);
    stage.run(Command::PasteEarlier);
    assert!(stage.shows("Nothing was copied yet"));
    stage.select(&["a.txt"]);
    stage.run(Command::Copy);
    stage.select(&["b.txt"]);
    stage.run(Command::Cut);
    stage.select(&["c.txt", "into"]);
    stage.run(Command::Copy);
    // The same again is moved up and not kept twice.
    stage.select(&["a.txt"]);
    stage.run(Command::Copy);
    assert_eq!(stage.app().files.copied.len(), 3);
    go(&mut stage, "into");
    stage.run(Command::PasteEarlier);
    assert!(stage.shows("2 items from") && stage.shows("into, c.txt"));
    // The third is what was cut. It is moved, and is no longer on the list.
    stage.press("3");
    assert!(stage.is("into/b.txt") && !stage.is("b.txt"));
    assert_eq!(stage.app().files.copied.len(), 2);
    assert!(stage.app().underway.cut.is_empty());
    stage.run(Command::PasteEarlier);
    stage.press("enter");
    assert!(stage.is("into/a.txt") && stage.is("a.txt"));
}

#[test]
fn as_many_are_kept_as_there_are_digits() {
    let mut stage = Stage::new(&["a.txt"]);
    for number in 0..KEPT + 4 {
        let path = stage.path(&number.to_string());
        stage.app().note_copied(&[path], false);
    }
    assert_eq!(stage.app().files.copied.len(), KEPT);
    let newest = (KEPT + 3).to_string();
    assert!(stage.app().files.copied[0].paths[0].ends_with(newest));
}

#[test]
fn a_set_says_what_is_in_it() {
    let set = |count: usize, folders| Set {
        paths: (0..count).map(|n| format!("/x/{n}").into()).collect(),
        cut: false,
        folders,
        from: "/x".into(),
        at: 0,
    };
    assert_eq!(set(1, 0).count(), "1 file");
    assert_eq!(set(2, 2).count(), "2 folders");
    assert_eq!(set(3, 1).count(), "3 items");
    assert_eq!(set(5, 0).names(), "0, 1, 2 and 2 more");
    let june = Path::new("2025").join("june");
    let end = end_of(&Path::new("/data/photos").join(&june));
    assert_eq!(end, june.display().to_string());
    assert_eq!(end_of("/data".as_ref()), "/data");
}
