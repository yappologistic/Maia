use maia_config::Command;

use crate::tests::Stage;

/// Chooses the folder that is typed.
fn answer(stage: &mut Stage, folder: &str) {
    let typed = format!("{}/", stage.path(folder).display());
    stage.app().type_place(typed.trim_end_matches('/'));
    stage.rest();
    stage.press("enter");
}

#[test]
fn copies_and_moves_go_to_the_folder_that_is_picked() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "far/deep/"]);
    stage.select(&["a.txt"]);
    stage.run(Command::CopyTo);
    assert!(stage.shows("Copy “a.txt” To"));
    answer(&mut stage, "far/deep");
    assert!(stage.is("far/deep/a.txt") && stage.is("a.txt"));
    let picked = stage.path("far/deep");
    assert_eq!(stage.app().saved.destinations, [picked]);
    stage.select(&["a.txt", "b.txt"]);
    stage.run(Command::MoveTo);
    assert!(stage.shows("Move 2 items To"));
    // It is there already: what then is asked.
    answer(&mut stage, "far/deep");
    assert!(stage.app().over.dialog.is_some());
    stage.press("escape");
}

#[test]
fn a_folder_that_makes_no_sense_is_not_taken() {
    let mut stage = Stage::new(&["far/deep/"]);
    stage.select(&["far"]);
    stage.run(Command::MoveTo);
    answer(&mut stage, "far/deep");
    assert!(stage.shows("A folder can't go inside itself"));
    assert!(stage.is("far/deep"));
}

#[test]
fn what_is_in_an_archive_is_copied_out() {
    let mut stage = Stage::new(&["pack/one.txt", "pack/two.txt", "out/"]);
    if !stage.lend(&["bsdtar"]) {
        return;
    }
    assert!(stage.done_by("bsdtar", &["-cf", "pack.tar", "pack"]));
    let panel = stage.app().panels.active();
    let inside = stage.path("pack.tar/pack");
    stage
        .window
        .update(move |app, _| app.go(panel, crate::tab::Moment::new(inside)));
    stage.rest();
    stage.select(&["one.txt"]);
    stage.run(Command::MoveTo);
    assert!(stage.shows("Extract it from the archive first"));
    stage.run(Command::CopyTo);
    answer(&mut stage, "out");
    let out = std::fs::read(stage.path("out/one.txt")).unwrap();
    assert_eq!(out, b"pack/one.txt");
    assert!(!stage.is("out/two.txt"));
}
