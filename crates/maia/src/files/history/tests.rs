use maia_config::Command;

use crate::tests::Stage;

/// Three changes: a folder for each of three files.
fn changed() -> Stage {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt"]);
    for name in ["a.txt", "b.txt", "c.txt"] {
        stage.select(&[name]);
        stage.run(Command::Trash);
    }
    assert_eq!(stage.names(), [""; 0]);
    stage
}

#[test]
fn all_up_to_the_chosen_change_is_taken_back_and_done_again() {
    let mut stage = changed();
    stage.run(Command::UndoHistory);
    assert!(stage.shows("Undo History"));
    // The newest is chosen; one further down takes both.
    stage.press("down");
    assert!(stage.shows("Undo 2 Changes"));
    stage.press("enter");
    assert_eq!(stage.names(), ["b.txt", "c.txt"]);
    assert!(stage.shows("Undid 2 changes"));
    // What was taken back is listed first, the last to be done again at the top.
    stage.run(Command::UndoHistory);
    stage.click("history/0");
    assert!(stage.shows("Redo 2 Changes"));
    stage.click("history/yes");
    assert_eq!(stage.names(), [""; 0]);
    assert!(stage.shows("Redid 2 changes"));
}

#[test]
fn steps_end_at_a_change_that_could_not_be_taken_back() {
    let mut stage = changed();
    // Something else is in the place of the second.
    std::fs::write(stage.path("b.txt"), "another").unwrap();
    stage.run(Command::UndoHistory);
    stage.press("end");
    assert!(stage.shows("Undo 3 Changes"));
    stage.press("enter");
    assert!(!stage.shows("Undid 3 changes"));
    assert_eq!(stage.names(), ["b.txt", "c.txt"]);
    std::fs::remove_file(stage.path("b.txt")).unwrap();
    stage.run(Command::Undo);
    stage.run(Command::Undo);
    assert_eq!(stage.names(), ["a.txt", "b.txt", "c.txt"]);
}

#[test]
fn with_nothing_changed_it_says_so() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::UndoHistory);
    assert!(stage.shows("Nothing was changed yet"));
    stage.press("enter");
    assert!(stage.app().over.dialog.is_none() && stage.is("a.txt"));
}
