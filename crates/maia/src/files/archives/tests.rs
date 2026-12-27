use std::fs;

use maia_config::Command;
use maia_ops::archive::Level;

use super::*;
use crate::tab::Moment;
use crate::tests::Stage;

/// A window that looks into `old.zip`, which has `notes/a.txt` and `top.txt`.
fn stage() -> Option<Stage> {
    let mut stage = Stage::new(&["notes/a.txt", "top.txt", "new.txt"]);
    if !stage.lend(&["bsdtar", "7z"]) {
        return None;
    }
    let task = Task::Compress {
        sources: vec![stage.path("notes"), stage.path("top.txt")],
        to: stage.path("old.zip"),
        level: Level::Fast,
        password: None,
    };
    stage.window.update(|app, _| app.start(task, None));
    stage.rest();
    fs::remove_dir_all(stage.path("notes")).unwrap();
    fs::remove_file(stage.path("top.txt")).unwrap();
    enter(&mut stage, "old.zip");
    assert_eq!(stage.names(), ["notes", "top.txt"]);
    Some(stage)
}

fn enter(stage: &mut Stage, place: &str) {
    let (place, panel) = (stage.path(place), stage.app().panels.active());
    stage
        .window
        .update(move |app, _| app.go(panel, Moment::new(place)));
    stage.rest();
}

fn choose(stage: &mut Stage, name: &str) {
    let path = stage.path(name);
    stage.app().tab_mut().choose_path(&path);
}

#[test]
fn what_is_chosen_is_taken_out_beside_the_archive() {
    let Some(mut stage) = stage() else { return };
    choose(&mut stage, "old.zip/top.txt");
    stage.run(Command::ExtractHere);
    assert!(stage.is("top.txt") && !stage.is("notes"));
    assert!(stage.shows("Extracted top.txt to Home"));
    stage.run(Command::Undo);
    assert!(!stage.is("top.txt"));
}

#[test]
fn what_is_in_a_folder_of_an_archive_is_added_up() {
    let Some(mut stage) = stage() else { return };
    let notes = stage.path("old.zip/notes");
    let total = stage.app().engines.totals.get(&notes);
    let total = total.expect("it is known with the list");
    assert_eq!((total.files, total.folders), (1, 0));
}

#[test]
fn all_of_an_archive_is_taken_out_from_within() {
    let Some(mut stage) = stage() else { return };
    // Below the last row nothing is chosen.
    let (x, y) = (600.0, 500.0);
    stage.window.pointer_move(x, y);
    stage.window.secondary_down(x, y);
    stage.window.secondary_up(x, y);
    stage.rest();
    let line = stage.called("menuitem", "Extract Here");
    stage.click(&line);
    stage.rest();
    assert!(stage.is("old/top.txt") && stage.is("old/notes/a.txt"));
}

#[test]
fn whole_archives_are_taken_out_from_the_list() {
    let Some(mut stage) = stage() else { return };
    enter(&mut stage, "");
    choose(&mut stage, "new.txt");
    stage.run(Command::ExtractHere);
    assert!(stage.shows("Choose an archive to extract first"));
    choose(&mut stage, "old.zip");
    stage.run(Command::ExtractHere);
    assert!(stage.is("old/top.txt") && stage.is("old/notes/a.txt"));
}

#[test]
fn things_are_deleted_and_come_back_with_undo() {
    let Some(mut stage) = stage() else { return };
    choose(&mut stage, "old.zip/top.txt");
    stage.run(Command::Trash);
    assert_eq!(stage.names(), ["notes"]);
    assert!(stage.shows("Deleted top.txt from old.zip"));
    stage.run(Command::Undo);
    assert_eq!(stage.names(), ["notes", "top.txt"]);
}

#[test]
fn a_new_folder_gets_its_name_before_it_is_made() {
    let Some(mut stage) = stage() else { return };
    stage.run(Command::NewFolder);
    stage.write("notes");
    stage.press("enter");
    assert!(stage.shows("There is a “notes” there already"));
    for _ in 0.."notes".len() {
        stage.press("backspace");
    }
    stage.write("photos");
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.names(), ["notes", "photos", "top.txt"]);
    assert_eq!(stage.chosen(), ["photos"]);
    stage.run(Command::NewFile);
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.names().len(), 4);
}

#[test]
fn a_name_is_changed_in_the_list() {
    let Some(mut stage) = stage() else { return };
    choose(&mut stage, "old.zip/top.txt");
    stage.run(Command::Rename);
    stage.write("notes");
    let edit = &mut stage.app().underway.rename.as_mut().unwrap().edit;
    assert_eq!(edit.text, "notes.txt");
    edit.text = "notes".into();
    stage.press("enter");
    assert!(stage.app().underway.rename.is_some(), "that name is taken");
    stage.app().underway.rename.as_mut().unwrap().edit.text = "end.txt".into();
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.names(), ["notes", "end.txt"]);
}

#[test]
fn files_are_put_in_and_a_taken_name_is_asked_about() {
    let Some(mut stage) = stage() else { return };
    let (new, archive) = (stage.path("new.txt"), stage.path("old.zip"));
    fs::write(stage.path("top.txt"), "newer").unwrap();
    let top = stage.path("top.txt");
    let into = archive.clone();
    stage
        .window
        .update(move |app, _| app.bring(vec![new], into, super::super::bring::Way::Move));
    stage.rest();
    assert_eq!(stage.names(), ["notes", "new.txt", "top.txt"]);
    assert!(stage.is("new.txt"), "putting things in is a copy");
    let into = archive.clone();
    stage
        .window
        .update(move |app, _| app.bring(vec![top], into, super::super::bring::Way::Copy));
    stage.rest();
    assert!(stage.shows("“top.txt” is in the archive already"));
    // Keep Both is the one that Return does.
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.names().len(), 4);
    let cancel = Cancel::new();
    let archives = stage.app().engines.archives.clone();
    let old = archives.read(&archive, Path::new("top.txt"), 99, &cancel);
    assert_eq!(old.unwrap(), b"top.txt");
}

#[test]
fn what_makes_no_sense_in_an_archive_is_said() {
    let Some(mut stage) = stage() else { return };
    choose(&mut stage, "old.zip/top.txt");
    stage.run(Command::Cut);
    assert!(stage.shows("copied out, not cut"));
    stage.run(Command::Duplicate);
    assert!(stage.shows("Copies and links are not made inside an archive"));
}

#[test]
fn a_file_in_an_archive_is_opened_from_a_copy() {
    let Some(mut stage) = stage() else { return };
    let Some(out) = stage.application("reader", "Reader", "text/plain") else {
        return;
    };
    choose(&mut stage, "old.zip/top.txt");
    stage.run(Command::Activate);
    let opened = stage.written(&out);
    let opened = Path::new(opened.trim());
    assert!(opened.starts_with(stage.folder.path().join("cache")));
    assert_eq!(fs::read(opened).unwrap(), b"top.txt");
}

#[test]
fn names_that_are_taken_get_a_number() {
    assert_eq!(free(None, Path::new(""), "New folder"), "New folder");
}
