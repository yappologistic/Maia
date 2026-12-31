//! What is done is done to what the person saw and chose, not to what took its place.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use maia_config::Command;
use maia_config::settings::MiddleClick;
use rune::PointerButton;

use super::Stage;
use crate::git::demo;

const PHOTO: &[u8] = include_bytes!("../../../maia-media/samples/grey.jpg");

#[test]
fn a_page_over_the_list_keeps_file_commands_from_what_it_hides() {
    let mut stage = Stage::harbor(demo::clean);
    stage.pick("README.md");
    let files = [
        Command::Trash,
        Command::DeletePermanent,
        Command::Rename,
        Command::Cut,
        Command::Copy,
        Command::Duplicate,
        Command::Activate,
        Command::Paste,
        Command::NewFolder,
    ];
    for command in [Command::Trash, Command::Rename, Command::NewFolder] {
        assert!(stage.app().can(command), "{command:?}");
    }
    for page in [Command::GitChanges, Command::SpaceUsed] {
        stage.run(page);
        assert!(stage.app().tab().page.is_some(), "{page:?}");
        for command in files {
            assert!(!stage.app().can(command), "{command:?} over {page:?}");
        }
        stage.press("delete");
        stage.press("shift delete");
        stage.run(Command::Trash);
        assert!(stage.is("harbor/README.md"));
        assert!(stage.app().over.dialog.is_none(), "over {page:?}");
        stage.app().close_page();
        stage.rest();
    }
    stage.press("delete");
    stage.comes_to("it is gone", |stage| !stage.is("harbor/README.md"));
}

#[test]
fn a_day_of_the_calendar_goes_to_the_trash() {
    let mut stage = Stage::new(&[]);
    for name in ["a.jpg", "b.jpg"] {
        std::fs::write(stage.path(name), PHOTO).unwrap();
    }
    stage.run(Command::Refresh);
    stage.run(Command::ViewCalendar);
    stage.window.update(|app, _| app.calendar_ready(false));
    stage.rest();
    stage.app().tab_mut().choice.clear();
    let path = stage.path("a.jpg");
    stage.app().tab_mut().choose_path(&path);
    stage.press("delete");
    stage.comes_to("it is gone", |stage| !stage.is("a.jpg"));
    assert!(stage.is("b.jpg"));
}

#[test]
fn a_finished_copy_leaves_a_newer_choice_alone() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt"]);
    stage.select(&["a.txt"]);
    stage.press("ctrl shift d");
    let copy = stage.chosen();
    assert!(copy != ["a.txt"] && copy.len() == 1, "{copy:?}");
    stage.press("ctrl shift d");
    assert_ne!(stage.chosen(), copy, "the newest copy is chosen");
    // The person goes on while it is still being made.
    stage.select(&["a.txt"]);
    stage.strike("ctrl shift d");
    stage.strike("end");
    stage.rest();
    assert_eq!(stage.names().len(), 6);
    assert_eq!(stage.chosen(), ["c.txt"]);
    stage.press("delete");
    assert!(!stage.is("c.txt") && stage.names().len() == 5);
}

#[test]
fn a_new_folder_is_not_named_over_a_newer_choice() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.select(&["a.txt"]);
    stage.press("ctrl shift n");
    assert!(stage.app().underway.rename.is_some());
    stage.press("escape");
    stage.select(&["a.txt"]);
    stage.strike("ctrl shift n");
    stage.strike("end");
    stage.rest();
    assert_eq!(stage.names().len(), 4);
    assert_eq!(stage.chosen(), ["b.txt"]);
    assert!(stage.app().underway.rename.is_none());
}

#[test]
fn an_action_runs_where_it_was_asked_for() {
    let mut stage = Stage::new(&["one/a.txt", "two/b.txt"]);
    stage.app().settings.custom_actions = vec![maia_config::settings::CustomAction {
        name: "Mark".into(),
        command: "touch marked".into(),
        confirm: true,
        ..Default::default()
    }];
    assert!(stage.lend(&["sh", "touch"]));
    stage.go("one");
    let action = stage.app().settings.custom_actions[0].clone();
    stage.app().run_own(&action, true);
    stage.rest();
    assert!(stage.shows("Run “Mark” in one?"));
    // The folder on screen changes below the question, as when another window asks for one.
    stage.go("two");
    stage.click("ask/0");
    stage.comes_to("it ran", |stage| {
        stage.is("one/marked") || stage.is("two/marked")
    });
    assert!(stage.is("one/marked"));
}

#[test]
fn a_question_about_a_file_is_not_about_another_of_its_name() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.select(&["a.txt"]);
    stage.run(Command::DeletePermanent);
    std::fs::rename(stage.path("b.txt"), stage.path("a.txt")).unwrap();
    stage.click("ask/0");
    stage.comes_to("it is said", |stage| {
        !stage.app().files.transfers.ended.is_empty()
    });
    assert_eq!(std::fs::read(stage.path("a.txt")).unwrap(), b"b.txt");
}

#[test]
fn a_name_is_typed_to_its_end_while_files_come() {
    for size in [(1000.0, 700.0), (420.0, 320.0)] {
        let mut stage = Stage::sized(size, &["a/x", "band/x", "night/x", "Sub/x", "b.txt"]);
        stage.run(Command::NewFolder);
        stage.press("b");
        for at in 0..12 {
            std::fs::write(stage.path(&format!("came{at}.txt")), "").unwrap();
            stage.rest();
            let typed = stage.app().underway.rename.as_ref();
            let typed = typed.map(|rename| rename.edit.text.clone());
            assert_eq!(typed.as_deref(), Some("b"), "{size:?} {at}");
        }
        stage.write("ox");
        stage.press("enter");
        assert!(stage.path("box").is_dir());
    }
}

#[test]
fn half_a_name_is_never_taken_because_a_file_came() {
    for view in [
        Command::ViewDetails,
        Command::ViewTree,
        Command::ViewList,
        Command::ViewMedium,
        Command::ViewLarge,
        Command::ViewColumns,
        Command::ViewStack,
    ] {
        let mut stage = Stage::new(&["b.txt", "m.txt", "z.txt"]);
        stage.run(view);
        stage.select(&["m.txt"]);
        stage.run(Command::Rename);
        for at in 0..12 {
            stage.write("w");
            std::fs::write(stage.path(&format!("0 came{at}.txt")), "").unwrap();
            stage.rest();
            assert!(stage.is("m.txt"), "{view:?} takes it after {at}");
        }
        // Whoever goes elsewhere means it.
        stage.window.pointer_move(600.0, 690.0);
        stage.window.pointer_down(600.0, 690.0);
        stage.window.pointer_up(600.0, 690.0);
        stage.rest();
        let name = format!("{}.txt", "w".repeat(12));
        stage.comes_to("it has its name", |stage| stage.is(&name));
        assert!(!stage.is("m.txt"), "{view:?}");
    }
}

/// The item with the number `id`, whatever order the disk lists them in.
fn numbered(stage: &mut Stage, id: u32) -> String {
    let path = stage.app().tab().path_of(id).unwrap();
    path.file_name().unwrap().to_str().unwrap().to_owned()
}

/// Another program takes away the item that was listed first, and all behind it have other numbers
/// than before. Few enough are listed that each is in sight: Rune lets go of what is no longer drawn.
/// The clock of the window stands still until that is seen, which takes some computers long: a button
/// that is held for half a second presses nothing twice.
fn renumber(stage: &mut Stage, name: &str) {
    let before = stage.item(name);
    let first = numbered(stage, 0);
    let first = stage.path(&first);
    if first.is_dir() {
        std::fs::remove_dir_all(first).unwrap();
    } else {
        std::fs::remove_file(first).unwrap();
    }
    let begun = Instant::now();
    while stage.item(name) == before {
        assert!(begun.elapsed().as_secs() < 30, "it keeps its number");
        stage.window.frame(0.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(stage.window.find(&before).is_some(), "it is another's now");
}

/// The point at the name of an item, where a drag of it begins.
fn grip(stage: &Stage, name: &str) -> (f32, f32) {
    stage.at(&format!("{}/name", stage.item(name)))
}

#[test]
fn a_file_that_is_held_is_the_one_that_is_carried() {
    let names: Vec<String> = (0..12).map(|n| format!("file{n:02}.txt")).collect();
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&files);
    let held = numbered(&mut stage, 5);
    let from = grip(&stage, &held);
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.window.frame(super::FRAME);
    assert_eq!(stage.chosen(), [held.as_str()]);
    renumber(&mut stage, &held);
    stage.window.pointer_move(from.0 + 40.0, from.1);
    stage.window.frame(super::FRAME);
    let carried = stage.app().carried_now().unwrap_or_default();
    assert_eq!(carried, [stage.path(&held)]);
    stage.window.pointer_up(from.0 + 40.0, from.1);
    stage.rest();
    assert_eq!(stage.chosen(), [held.as_str()]);
}

/// Also when the folder is read again while the button is down.
#[test]
fn what_is_pressed_is_what_opens() {
    let folders: Vec<String> = (0..12).map(|n| format!("dir{n:02}/in{n:02}.txt")).collect();
    let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
    for view in [
        Command::ViewDetails,
        Command::ViewTree,
        Command::ViewColumns,
    ] {
        for button in [PointerButton::Primary, PointerButton::Middle] {
            let mut stage = Stage::new(&folders);
            stage.app().settings.middle_click = MiddleClick::OpenInNewTab;
            stage.run(view);
            let held = numbered(&mut stage, 5);
            let (x, y) = grip(&stage, &held);
            stage.window.pointer_move(x, y);
            if button == PointerButton::Primary {
                stage.window.pointer_down(x, y);
                stage.window.pointer_up(x, y);
            }
            stage.window.button_down(x, y, button);
            // The window hears of the press with its next frame.
            stage.window.frame(super::FRAME);
            renumber(&mut stage, &held);
            stage.window.button_up(x, y, button);
            stage.rest();
            let is_new = button == PointerButton::Middle;
            let app = stage.app();
            let tabs = app.panels.now().tabs();
            let shown: Vec<PathBuf> = tabs.iter().map(|tab| tab.path.clone()).collect();
            let meant = stage.path(&held);
            assert!(shown.contains(&meant), "{view:?} {button:?}: {shown:?}");
            assert_eq!(shown.len(), 1 + usize::from(is_new), "{view:?} {button:?}");
        }
    }
}
