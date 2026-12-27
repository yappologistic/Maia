use std::fs;

use maia_config::Command;

use crate::tests::Stage;

fn chosen(command: Command) -> Stage {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.jpg", "other.txt"]);
    stage.select(&["a.txt", "b.txt", "c.jpg"]);
    stage.run(command);
    stage
}

#[test]
fn rules_make_the_names_and_undo_brings_the_old_ones_back() {
    let mut stage = chosen(Command::BatchRename);
    assert!(stage.shows("Rename 3 items") && stage.shows("Nothing changes yet"));
    stage.write("Trip ##");
    assert!(stage.shows("3 to rename"));
    stage.click("naming/start");
    stage.write("9");
    stage.press("enter");
    assert_eq!(
        stage.names(),
        ["other.txt", "Trip 09.txt", "Trip 10.txt", "Trip 11.jpg"]
    );
    assert_eq!(fs::read(stage.path("Trip 11.jpg")).unwrap(), b"c.jpg");
    assert_eq!(stage.app().tab().targets().len(), 3);
    stage.run(Command::Undo);
    assert_eq!(stage.names(), ["a.txt", "b.txt", "c.jpg", "other.txt"]);
}

/// The folder may be read when some of the files have their new names and others not yet.
#[test]
fn all_that_was_renamed_is_chosen_however_it_comes() {
    let mut stage = chosen(Command::Refresh);
    let new = ["x.txt", "y.txt", "z.jpg"];
    let paths = new.map(|name| stage.path(name));
    stage.app().tab_mut().choose_when_read(&paths);
    for (at, (old, new)) in ["a.txt", "b.txt", "c.jpg"].iter().zip(new).enumerate() {
        fs::rename(stage.path(old), stage.path(new)).unwrap();
        stage.run(Command::Refresh);
        assert_eq!(stage.app().tab().targets(), paths[..=at]);
    }
    // Not when the person goes on in the middle of it.
    let more = [stage.path("a.txt"), stage.path("b.txt")];
    stage.app().tab_mut().choose_when_read(&more);
    fs::write(&more[0], "").unwrap();
    stage.run(Command::Refresh);
    assert_eq!(stage.app().tab().targets(), more[..1]);
    stage.select(&["other.txt"]);
    fs::write(&more[1], "").unwrap();
    stage.run(Command::Refresh);
    assert_eq!(stage.app().tab().targets(), [stage.path("other.txt")]);
}

#[test]
fn a_name_that_is_taken_stops_all_of_them() {
    let mut stage = chosen(Command::BatchRename);
    stage.click("naming/find");
    stage.write("A");
    stage.click("naming/with");
    stage.write("other");
    assert!(stage.shows("already there") && stage.shows("1 name can't be used"));
    stage.press("enter");
    assert!(stage.is("a.txt") && stage.shows("Rename 3 items"));
    // Only a small a is there.
    stage.click("naming/exact");
    assert!(stage.shows("Nothing changes yet"));
    stage.click("naming/exact");
    stage.click("naming/find");
    stage.press("ctrl a");
    stage.write("(a|b)");
    stage.click("naming/regex");
    stage.click("naming/with");
    stage.press("ctrl a");
    stage.write("$1$1");
    stage.click("naming/case/2");
    stage.press("escape");
    assert!(stage.app().over.dialog.is_none() && stage.is("a.txt"));
}

#[test]
fn letters_and_expressions_change_names() {
    let mut stage = chosen(Command::BatchRename);
    stage.click("naming/find");
    stage.write("(a|b)");
    stage.click("naming/regex");
    stage.click("naming/with");
    stage.write("$1$1");
    stage.click("naming/case/2");
    stage.click("naming/yes");
    assert_eq!(stage.names(), ["AA.txt", "BB.txt", "C.jpg", "other.txt"]);
}

#[test]
fn renaming_several_types_into_all_names() {
    let mut stage = chosen(Command::Rename);
    assert!(stage.shows("Type in All"));
    // The name before the ending is chosen, so typing replaces it.
    stage.press("home");
    stage.write("My ");
    assert!(stage.shows("3 to rename"));
    stage.press("end");
    stage.press("backspace");
    stage.write("x");
    stage.press("enter");
    assert_eq!(
        stage.names(),
        ["My a.txx", "My b.txx", "My c.jpx", "other.txt"]
    );
    stage.run(Command::Undo);
    assert!(stage.is("a.txt"));
}

#[test]
fn numbers_and_letters_are_put_into_all_names() {
    let mut stage = chosen(Command::Rename);
    stage.write("photo ");
    assert!(stage.shows("same as another"));
    stage.click("naming/insert");
    let line = stage.called("menuitem", "Number");
    stage.click(&line);
    assert!(stage.shows("3 to rename"));
    stage.click("naming/letters");
    let line = stage.called("menuitem", "UPPER CASE");
    stage.click(&line);
    stage.click("naming/yes");
    let names = stage.names();
    assert_eq!(
        names,
        ["other.txt", "photo 1.txt", "photo 2.txt", "photo 3.jpg"]
    );
}

#[test]
fn a_line_is_pasted_into_each_name() {
    let mut stage = chosen(Command::Rename);
    stage.board.set_text("one\ntwo\nthree");
    stage.press("ctrl v");
    stage.press("enter");
    assert_eq!(
        stage.names(),
        ["one.txt", "other.txt", "three.jpg", "two.txt"]
    );
}
