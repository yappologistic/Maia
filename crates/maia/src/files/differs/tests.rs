use std::fs;

use maia_config::Command;

use crate::tests::Stage;

fn stage(old: &str, new: &str) -> Option<Stage> {
    let mut stage = Stage::new(&["c.txt"]);
    if !stage.lend(&["git"]) {
        return None;
    }
    fs::write(stage.path("a.txt"), old).unwrap();
    fs::write(stage.path("b.txt"), new).unwrap();
    stage.run(Command::Refresh);
    Some(stage)
}

#[test]
fn two_files_are_needed() {
    let Some(mut stage) = stage("a", "b") else {
        return;
    };
    stage.select(&["a.txt"]);
    stage.run(Command::CompareFiles);
    assert!(stage.shows("Choose two files to compare"));
    stage.select(&["a.txt", "b.txt", "c.txt"]);
    stage.run(Command::CompareFiles);
    assert!(stage.app().tab().page.is_none());
}

#[test]
fn what_differs_is_shown_in_one_list_and_side_by_side() {
    let Some(mut stage) = stage("same\nold line\n", "same\nnew line\nmore\n") else {
        return;
    };
    stage.select(&["a.txt", "b.txt"]);
    stage.run(Command::CompareFiles);
    for words in ["old line", "new line", "more", "2 lines added"] {
        assert!(stage.shows(words), "no {words}");
    }
    assert!(stage.shows("c.txt"), "the list is still there");
    // Two sides need more room than there is beside the list.
    assert_eq!(stage.count("differs/way"), 0);
    let whole = stage.called("button", "Whole Panel");
    stage.click(&whole);
    stage.click("differs/way/1");
    assert!(stage.app().settings.diff_side);
    assert!(stage.shows("old line") && stage.shows("new line"));
    stage.click("differs/turn");
    assert!(stage.shows("1 line added"));
    stage.press("escape");
    assert!(!stage.shows("1 line added") && stage.shows("c.txt"));
}

#[test]
fn files_that_are_the_same_are_said_to_be() {
    let Some(mut stage) = stage("same\n", "same\n") else {
        return;
    };
    stage.select(&["a.txt", "b.txt"]);
    stage.run(Command::CompareFiles);
    assert!(stage.shows("The files are the same"));
}
