use std::fs;

use super::*;
use crate::tab::MOST_OPEN;

/// The names of the rows, from the top.
fn rows(stage: &Stage) -> Vec<String> {
    stage.labels("row")
}

fn deep() -> Stage {
    let mut stage = Stage::sized(
        (1000.0, 700.0),
        &["a/x/deep/leaf", "a/y", "b/c/d.txt", "e.txt"],
    );
    assert!(maia_testkit::link(stage.path("a"), &stage.path("b/round")));
    maia_testkit::fill(&stage.path("b"), &[".dark/night/"]);
    stage.app().set_zoom(0.1);
    stage.rest();
    assert_eq!(rows(&stage), ["a", "b", "e.txt"]);
    stage
}

#[test]
fn ctrl_e_opens_everything_in_the_tree_and_folds_it_again() {
    let mut stage = deep();
    let all = [
        "a", "x", "deep", "leaf", "y", "b", "c", "d.txt", "round", "e.txt",
    ];
    stage.press("ctrl e");
    assert!(!stage.app().tab().flat);
    assert_eq!(rows(&stage), all, "links and what is hidden stay closed");
    assert_eq!(stage.app().is_on(Command::ToggleFlatten), Some(true));
    // A folder far down is watched too.
    fs::write(stage.path("a/x/deep/new"), "").unwrap();
    stage.comes_to("the new file", |stage| {
        rows(stage).contains(&"new".to_owned())
    });
    stage.press("ctrl e");
    assert_eq!(rows(&stage), ["a", "b", "e.txt"]);
}

#[test]
fn shift_opens_and_folds_all_below_one_folder() {
    let mut stage = deep();
    let below = ["a", "x", "deep", "leaf", "y", "b", "e.txt"];
    let a = stage.item("a");
    stage.click(&a);
    stage.press("shift right");
    assert_eq!(rows(&stage), below);
    stage.press("shift left");
    assert_eq!(rows(&stage), ["a", "b", "e.txt"]);
    let arrow = format!("{a}/arrow");
    let press = |stage: &mut Stage| {
        stage.hold("shift");
        let (x, y) = stage.at(&arrow);
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.pointer_up(x, y);
        stage.hold("");
        stage.rest();
    };
    press(&mut stage);
    assert_eq!(rows(&stage), below);
    press(&mut stage);
    assert_eq!(rows(&stage), ["a", "b", "e.txt"]);
}

#[test]
fn opening_everything_ends_with_escape_and_after_so_many_folders() {
    let mut stage = Stage::sized((1000.0, 700.0), &["a/x.txt"]);
    for at in 0..MOST_OPEN + 40 {
        fs::create_dir_all(stage.path(&format!("many/{at:05}/in"))).unwrap();
    }
    stage.app().set_zoom(0.1);
    // News of the folder comes when the system sends it.
    stage.comes_to("the new folder", |stage| stage.shows("many"));
    let below = stage.path("");
    let id = stage.app().panels.active();
    // Not a frame goes by before Escape.
    stage.app().unfold_all(id, &below, true);
    assert!(stage.app().tab().deep.is_going());
    stage.strike("escape");
    stage.window.frame(super::super::FRAME);
    assert!(!stage.app().tab().deep.is_going());
    let open = stage.app().tab().open.len();
    assert!(open < MOST_OPEN / 2, "{open} are open");
    stage.app().unfold_all(id, &below, true);
    stage.comes_to("the end", |stage| !stage.window.state.tab().deep.is_going());
    assert_eq!(stage.app().tab().open.len(), MOST_OPEN);
    assert!(stage.shows("only 5,000 folders opened"));
}

#[test]
fn what_changed_below_an_open_folder_in_another_view_is_there_in_the_tree() {
    let mut stage = deep();
    let a = stage.item("a");
    stage.click(&a);
    stage.press("right");
    assert_eq!(rows(&stage), ["a", "x", "y", "b", "e.txt"]);
    for other in [Command::ViewList, Command::ViewColumns, Command::ViewStack] {
        stage.run(other);
        fs::rename(stage.path("a/y"), stage.path("a/z")).unwrap();
        // Something beside it too: then the folder itself is read again meanwhile.
        fs::write(stage.path("f.txt"), "").unwrap();
        stage.comes_to("the new file", |stage| {
            let tab = stage.app().tab();
            tab.view.all.files == 2 && !tab.is_behind()
        });
        stage.run(Command::ViewTree);
        stage.rest();
        assert_eq!(
            rows(&stage),
            ["a", "x", "z", "b", "e.txt", "f.txt"],
            "{other:?}"
        );
        fs::rename(stage.path("a/z"), stage.path("a/y")).unwrap();
        fs::remove_file(stage.path("f.txt")).unwrap();
        stage.comes_to("what it was", |stage| {
            rows(stage) == ["a", "x", "y", "b", "e.txt"]
        });
    }
}
