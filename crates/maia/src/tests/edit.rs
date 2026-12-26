//! Changing a small text in the panel beside a list.

use maia_config::Command;
use rune::QuitResponse;

use super::Stage;

/// A window where the text of `notes.txt` is being changed.
fn editing() -> Stage {
    let mut stage = Stage::new(&["notes.txt", "folder/"]);
    std::fs::write(stage.path("notes.txt"), "one lamp\ntwo lamps\n").unwrap();
    stage.run(Command::Refresh);
    stage.choose("notes.txt");
    stage.press("shift f4");
    assert!(stage.app().panels.now().inspector, "the panel opens");
    stage
}

fn text(stage: &mut Stage) -> String {
    let id = stage.app().panels.active();
    let edited = stage.app().edited(id).map(|edit| edit.text.clone());
    edited.unwrap_or_default()
}

fn on_disk(stage: &Stage) -> String {
    std::fs::read_to_string(stage.path("notes.txt")).unwrap()
}

#[test]
fn what_is_typed_is_saved_and_undone() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("No ");
    assert_eq!(text(&mut stage), "No one lamp\ntwo lamps\n");
    assert!(stage.shows("Not saved"));
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    stage.press("ctrl s");
    assert_eq!(on_disk(&stage), "No one lamp\ntwo lamps\n");
    assert!(stage.shows("Saved notes.txt") && !stage.shows("Not saved"));
    stage.press("escape");
    assert!(text(&mut stage).is_empty(), "it is over");
    assert!(stage.shows("No one lamp"), "the preview has the new text");
    stage.run(Command::Undo);
    stage.wait_until(|stage| on_disk(stage) == "one lamp\ntwo lamps\n");
}

#[test]
fn keys_of_the_window_do_not_reach_the_list_while_one_types() {
    let mut stage = editing();
    stage.press("ctrl a");
    stage.press("delete");
    assert_eq!(text(&mut stage), "");
    assert!(stage.is("notes.txt"));
    stage.write("a b");
    assert_eq!(text(&mut stage), "a b");
}

#[test]
fn a_change_that_is_not_saved_is_asked_about() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    stage.press("escape");
    assert!(stage.shows("Save the changes to “notes.txt”?"));
    stage.click("edit/back");
    assert_eq!(text(&mut stage), "xone lamp\ntwo lamps\n");
    // The panel closes, the change is still there.
    stage.run(Command::ToggleInspector);
    assert!(stage.shows("Save the changes to “notes.txt”?"));
    stage.click("edit/back");
    assert!(stage.app().panels.now().inspector);
    assert_eq!(text(&mut stage), "xone lamp\ntwo lamps\n");
    stage.run(Command::ToggleInspector);
    stage.click("edit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert!(stage.app().dialog.is_none());
    stage.press("shift f4");
    stage.press("ctrl home");
    stage.write("y");
    stage.press("escape");
    stage.click("edit/no");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert_eq!(text(&mut stage), "");
}

#[test]
fn a_file_that_something_else_wrote_is_not_lost() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    std::fs::write(stage.path("notes.txt"), "newer").unwrap();
    stage.press("ctrl s");
    assert!(stage.shows("“notes.txt” has changed on the disk"));
    assert_eq!(on_disk(&stage), "newer");
    stage.click("edit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
}

#[test]
fn a_file_is_not_saved_when_the_one_before_cannot_be_kept() {
    let mut stage = editing();
    let trash = stage.app().engines.around.trash.clone();
    // Something else has the place of the folder for what is thrown away.
    std::fs::write(trash.join("files"), "").unwrap();
    stage.press("ctrl home");
    stage.write("x");
    stage.press("ctrl s");
    assert!(stage.shows("Couldn't save notes.txt: "));
    assert!(stage.shows("Not saved"));
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    std::fs::remove_file(trash.join("files")).unwrap();
    stage.press("ctrl s");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert!(stage.shows("Saved notes.txt"));
}

#[test]
fn the_window_does_not_close_over_a_change() {
    let mut stage = editing();
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
    stage.press("ctrl home");
    stage.write("x");
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.rest();
    assert!(stage.shows("“notes.txt” has changes not saved"));
    stage.click("quit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
}

#[test]
fn words_are_found_and_replaced() {
    let mut stage = editing();
    stage.press("ctrl h");
    stage.write("lamp");
    assert!(stage.shows("1 of 2"));
    let id = stage.app().panels.active();
    stage.app().inspect.typed_mut(id).replace.text = "light".into();
    let replace = stage.called("button", "Replace");
    stage.click(&replace);
    assert_eq!(text(&mut stage), "one light\ntwo lamps\n");
    let all = stage.called("button", "All");
    stage.click(&all);
    assert_eq!(text(&mut stage), "one light\ntwo lights\n");
    assert!(stage.shows("Replaced 1"));
}

#[test]
fn what_cannot_be_edited_says_why() {
    let mut stage = Stage::new(&["folder/", "big.txt"]);
    std::fs::write(stage.path("big.txt"), "a\n".repeat(200_000)).unwrap();
    stage.run(Command::Refresh);
    stage.choose("folder");
    stage.press("shift f4");
    assert!(stage.shows("Can't edit folder: "));
    stage.choose("big.txt");
    stage.press("shift f4");
    assert!(stage.shows("Can't edit big.txt: "));
}
