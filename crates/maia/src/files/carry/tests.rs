use std::fs;

use maia_base::{bin, the_bin};
use maia_config::Command;
use rune::DragOperations;

use super::*;
use crate::tests::Stage;

/// A window on a folder with a file and a folder, and another tab on a second folder.
fn stage() -> Stage {
    let mut stage = Stage::new(&["a.txt", "b.txt", "into/", "Music/"]);
    stage.app().settings.show_ext = true;
    stage.rest();
    stage
}

/// The words of the item `name`, which carry it.
fn grip(stage: &Stage, name: &str) -> (f32, f32) {
    let (x, y) = stage.at(&format!("{}/name", stage.item(name)));
    (x, y)
}

/// Files that are let go wait for the next picture of the window.
fn settle(stage: &mut Stage) {
    stage.window.frame(0.02);
    stage.window.frame(0.02);
    stage.rest();
}

fn drag(stage: &mut Stage, name: &str, to: &str) {
    let to = stage.at(to);
    let from = grip(stage, name);
    stage.carry(from, to);
}

#[test]
fn files_go_into_the_folder_they_are_let_go_on_and_come_back() {
    let mut stage = stage();
    let into = stage.item("into");
    drag(&mut stage, "a.txt", &into);
    assert!(stage.is("into/a.txt") && !stage.is("a.txt"));
    assert!(stage.shows("Moved a.txt to into"));
    stage.run(Command::Undo);
    assert!(stage.is("a.txt") && !stage.is("into/a.txt"));
}

#[test]
fn keys_say_whether_things_are_copied_or_linked() {
    let mut stage = stage();
    let into = stage.item("into");
    stage.hold("copying");
    drag(&mut stage, "a.txt", &into);
    assert!(stage.is("into/a.txt") && stage.is("a.txt"));
    stage.hold("linking");
    drag(&mut stage, "b.txt", &into);
    let link = fs::read_link(stage.path("into/b.txt")).unwrap();
    assert_eq!(link, stage.path("b.txt"));
}

#[test]
fn what_will_happen_is_said_and_a_folder_never_goes_into_itself() {
    let mut stage = stage();
    stage.run(Command::SelectAll);
    let from = grip(&stage, "a.txt");
    let music = format!("place/{}", stage.path("Music").display());
    let trash = format!("place/{}", stage.app().engines.around.bin.front().display());
    let (own, to) = (stage.at(&music), stage.at(&trash));
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.window.pointer_move(from.0 + 20.0, from.1);
    stage.window.frame(0.02);
    assert_eq!(stage.app().files.carry.as_ref().unwrap().paths.len(), 4);
    // Music is among them.
    stage.window.pointer_move(own.0, own.1);
    stage.window.frame(0.02);
    stage.window.frame(0.02);
    assert_eq!(stage.app().carry_does(), None);
    stage.window.pointer_move(to.0, to.1);
    stage.window.frame(0.02);
    stage.window.frame(0.02);
    assert_eq!(
        stage.app().carry_does().as_deref(),
        Some(concat!("Move to ", bin!()))
    );
    stage.window.pointer_up(to.0, to.1);
    stage.rest();
    assert!(!stage.is("a.txt") && !stage.is("Music"));
    stage.run(Command::Undo);
    assert!(stage.is("a.txt") && stage.is("Music"));
}

#[test]
fn the_sidebar_a_tab_and_the_path_take_files() {
    let mut stage = stage();
    let music = format!("place/{}", stage.path("Music").display());
    drag(&mut stage, "a.txt", &music);
    assert!(stage.is("Music/a.txt"));

    let into = stage.path("into");
    let panel = stage.app().panels.active();
    stage.window.update(move |app, _| {
        app.new_tab(panel, crate::tab::Moment::new(into), false);
    });
    stage.rest();
    let tab = stage.app().panels.now().tabs()[1].id;
    drag(&mut stage, "b.txt", &format!("tab/{tab}"));
    assert!(stage.is("into/b.txt"));

    stage
        .window
        .update(move |app, tx| app.show_tab(panel, tab, tx));
    stage.rest();
    let home = format!("crumb/{}", stage.folder.path().join("home").display());
    drag(&mut stage, "b.txt", &home);
    assert!(stage.is("b.txt") && !stage.is("into/b.txt"));
}

#[test]
fn a_tab_comes_to_the_front_when_files_are_held_over_it() {
    let mut stage = stage();
    let into = stage.path("into");
    let panel = stage.app().panels.active();
    stage.window.update(move |app, _| {
        app.new_tab(panel, crate::tab::Moment::new(into), false);
    });
    stage.rest();
    let (front, tab) = {
        let tabs = stage.app().panels.now().tabs();
        (tabs[0].id, tabs[1].id)
    };
    let (from, to) = (grip(&stage, "a.txt"), stage.at(&format!("tab/{tab}")));
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.window.pointer_move(from.0 + 20.0, from.1);
    stage.window.pointer_move(to.0, to.1);
    stage.window.frame(0.02);
    assert_eq!(stage.app().tab().id, front);
    std::thread::sleep(SPRING);
    stage.window.frame(0.7);
    stage.window.frame(0.02);
    assert_eq!(stage.app().tab().id, tab);
    let list = stage.at(&format!("body/{panel}"));
    stage.window.pointer_move(list.0, list.1);
    stage.window.frame(0.02);
    stage.window.pointer_up(list.0, list.1);
    stage.rest();
    assert!(stage.is("into/a.txt") && !stage.is("a.txt"));
}

#[test]
fn files_of_other_programs_are_copied_unless_told_otherwise() {
    let mut stage = stage();
    let other = stage.folder.path().join("other");
    fs::create_dir(&other).unwrap();
    for name in ["x.txt", "y.txt"] {
        fs::write(other.join(name), "x").unwrap();
    }
    let panel = stage.app().panels.active();
    let list = stage.at(&format!("body/{panel}"));
    stage
        .window
        .drop_files(vec![other.join("x.txt")], Some(list));
    settle(&mut stage);
    assert!(stage.is("x.txt") && other.join("x.txt").exists());

    let moving = Stage::mods_of("moving");
    let into = stage.at(&stage.item("into"));
    let all = DragOperations::COPY | DragOperations::MOVE;
    stage
        .window
        .drop_files_with(vec![other.join("y.txt")], Some(into), moving, all, None);
    settle(&mut stage);
    assert!(stage.is("into/y.txt") && !other.join("y.txt").exists());
}

/// Lets go at `into` what the system carries for this window, which allows all that is done here.
fn drop_own(stage: &mut Stage, path: PathBuf, into: (f32, f32)) {
    let all = of_system(&[]).operations();
    stage
        .window
        .drop_files_with(vec![path], Some(into), Mods::default(), all, None);
}

#[test]
fn what_left_the_window_and_comes_back_is_moved_as_if_it_never_had() {
    let mut stage = stage();
    let path = stage.path("a.txt");
    let away = Carry::new(stage.app(), [path.clone()].into(), true);
    stage.app().files.away = Some(away);
    let into = stage.at(&stage.item("into"));
    drop_own(&mut stage, path, into);
    settle(&mut stage);
    assert!(stage.is("into/a.txt") && !stage.is("a.txt"));
}

#[test]
fn the_right_button_asks_what_is_done() {
    for (line, there, here) in [(1, true, false), (2, true, true), (3, true, true)] {
        let mut stage = stage();
        let (from, to) = (grip(&stage, "a.txt"), stage.at(&stage.item("into")));
        stage.window.pointer_move(from.0, from.1);
        stage.window.secondary_down(from.0, from.1);
        stage.window.frame(0.02);
        stage.window.pointer_move(from.0 + 10.0, from.1 + 4.0);
        stage.window.frame(0.02);
        stage.window.pointer_move(to.0, to.1);
        stage.window.frame(0.02);
        stage.window.frame(0.02);
        stage.window.secondary_up(to.0, to.1);
        stage.rest();
        assert!(stage.shows("Move Here") && stage.shows("Link Here"));
        assert!(!stage.is("into/a.txt"), "nothing happens before the answer");
        for _ in 0..line {
            stage.press("down");
        }
        stage.press("enter");
        assert_eq!((stage.is("into/a.txt"), stage.is("a.txt")), (there, here));
        let is_link = stage.path("into/a.txt").is_symlink();
        assert_eq!(is_link, line == 3);
    }
}

#[test]
fn a_right_press_that_does_not_move_is_a_menu() {
    let mut stage = stage();
    let at = grip(&stage, "a.txt");
    stage.window.pointer_move(at.0, at.1);
    stage.window.secondary_down(at.0, at.1);
    stage.window.secondary_up(at.0, at.1);
    stage.rest();
    assert!(stage.app().over.popup.is_some() && !stage.shows("Move Here"));
}

#[test]
fn folders_let_go_on_the_bookmarks_become_some() {
    let mut stage = stage();
    let music = stage.path("Music");
    stage.app().saved.bookmarks.push(music);
    stage.rest();
    drag(&mut stage, "into", "section/bookmarks");
    let into = stage.path("into");
    assert_eq!(stage.app().saved.bookmarks.last(), Some(&into));
}

#[test]
fn a_program_is_started_with_files_only_after_a_question() {
    let mut stage = Stage::new(&["a.txt"]);
    let out = stage.folder.path().join("out");
    let script = format!("echo \"$1\" > '{}'", out.display());
    let tool = maia_testkit::stand_in(&stage.path(""), "tool", &script);
    let tool = place::name(&tool);
    stage.run(Command::Refresh);
    let to = stage.item(&tool);
    drag(&mut stage, "a.txt", &to);
    assert!(stage.shows(&format!("Open a.txt with “{tool}”?")) && !out.exists());
    stage.click("ask/0");
    for _ in 0..500 {
        if fs::read_to_string(&out).is_ok_and(|text| text.contains("a.txt")) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it was not started");
}

#[test]
fn files_wait_on_the_shelf_until_they_are_put_somewhere() {
    let mut stage = stage();
    stage.press("down");
    stage.run(Command::SelectAll);
    stage.window.update(|app, _| {
        let tab = app.tab_mut();
        let ids: Vec<u32> = tab.view.items.clone();
        tab.choice.clear();
        for id in ids {
            if tab.item(id).is_some_and(|item| !item.is_folder()) {
                tab.choice.toggle(id);
            }
        }
    });
    stage.run(Command::AddToShelf);
    assert!(stage.shows("Shelf") && stage.shows("Move Here"));
    let into = stage.path("into");
    let panel = stage.app().panels.active();
    stage
        .window
        .update(move |app, _| app.go(panel, crate::tab::Moment::new(into)));
    stage.rest();
    stage.run(Command::ShelfCopyHere);
    assert!(stage.is("into/a.txt") && stage.is("a.txt"));
    assert!(stage.shows("Move Here"), "a copy keeps the shelf");
    stage.run(Command::Undo);
    stage.run(Command::ShelfMoveHere);
    assert!(stage.is("into/b.txt") && !stage.is("b.txt"));
    assert!(!stage.shows("Move Here"), "what was moved is off the shelf");
}

#[test]
fn the_shelf_takes_what_is_dragged_there_and_lets_go_of_what_is_gone() {
    let mut stage = stage();
    let from = grip(&stage, "a.txt");
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.window.pointer_move(from.0 + 20.0, from.1);
    stage.window.frame(0.02);
    stage.window.frame(0.02);
    let to = stage.at("shelf");
    stage.window.pointer_move(to.0, to.1);
    stage.window.frame(0.02);
    stage.window.pointer_up(to.0, to.1);
    stage.rest();
    assert_eq!(stage.app().files.shelf.paths(), [stage.path("a.txt")]);
    fs::remove_file(stage.path("a.txt")).unwrap();
    stage.window.update(|app, _| app.look_at_shelf());
    for _ in 0..500 {
        stage.window.frame(0.02);
        if stage.app().files.shelf.paths().is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("it is still there");
}

#[test]
fn clearing_the_shelf_leaves_the_files() {
    let mut stage = stage();
    let path = stage.path("a.txt");
    stage.window.update(|app, _| app.put_on_shelf(vec![path]));
    stage.run(Command::ClearShelf);
    assert!(stage.is("a.txt") && !stage.shows("Move Here"));
}

#[test]
fn keys_pressed_on_the_way_change_what_is_said() {
    let mut stage = stage();
    let (from, to) = (grip(&stage, "a.txt"), stage.at(&stage.item("into")));
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.window.pointer_move(from.0 + 20.0, from.1);
    stage.window.pointer_move(to.0, to.1);
    stage.window.frame(0.02);
    stage.window.frame(0.02);
    assert_eq!(stage.app().carry_does().as_deref(), Some("Move to into"));
    stage.hold("copying");
    stage.window.frame(0.02);
    assert_eq!(stage.app().carry_does().as_deref(), Some("Copy to into"));
    stage.window.pointer_up(to.0, to.1);
    stage.rest();
    assert!(stage.is("into/a.txt") && stage.is("a.txt"));
}

#[test]
fn nothing_is_copied_into_the_trash() {
    let mut stage = stage();
    let trash = stage.app().engines.around.bin.front();
    let place = format!("place/{}", trash.display());
    stage.hold("copying");
    drag(&mut stage, "a.txt", &place);
    stage.hold("");
    assert!(stage.is("a.txt"), "the original was moved there");
    // From the shelf, or with the menu of the right button.
    let paths = vec![stage.path("a.txt")];
    stage.app().bring(paths, trash, Way::Copy);
    stage.rest();
    assert!(stage.is("a.txt") && stage.shows(concat!("Not into ", the_bin!())));
    drag(&mut stage, "a.txt", &place);
    assert!(!stage.is("a.txt"));
}

/// Our own drag ends with the change to another window, for which the pointer need not leave this
/// one. The system's does not.
#[test]
fn what_is_carried_goes_to_the_system_before_the_window_can_be_changed() {
    for held in [Mods::SHIFT, Mods::ALT, Mods::LOGO] {
        let mut stage = stage();
        stage.window.set_os_drag(true);
        let (x, y) = grip(&stage, "a.txt");
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.frame(0.02);
        stage.window.pointer_move(x + 60.0, y + 60.0);
        stage.window.frame(0.02);
        assert!(stage.app().files.carry.is_some());
        stage.window.update(|app: &mut App, tx| {
            app.keys_held(held, tx);
        });
        let gone = stage.window.take_drag_out().map(|gone| gone.item);
        let wanted =
            (can::SWITCH_IN_DRAG && held != Mods::SHIFT).then(|| of_system(&[stage.path("a.txt")]));
        // Or no drop in this window would work any longer.
        assert!(gone.as_ref().is_none_or(DragItem::drops_within_app));
        assert_eq!(gone, wanted, "{held:?}");
        stage.window.frame(0.02);
        // They are known again when they come back.
        assert_eq!(stage.app().files.away.is_some(), wanted.is_some());
        assert_eq!(stage.app().files.carry.is_none(), wanted.is_some());
    }
}

/// Windows says that the drag is over before this window hears what was let go in it.
#[test]
fn what_the_system_carried_is_moved_when_it_ends_in_this_window() {
    for late in [false, true] {
        let mut stage = stage();
        stage.window.set_os_drag(true);
        let (x, y) = grip(&stage, "a.txt");
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.frame(0.02);
        stage.window.pointer_move(x + 60.0, y + 60.0);
        stage.window.frame(0.02);
        let item = of_system(&[stage.path("a.txt")]);
        stage
            .window
            .update(|_: &mut App, tx| tx.handoff_drag_out(item));
        let gone = stage.window.take_drag_out().unwrap();
        stage.window.frame(0.02);
        let ends = stage.window.drag_end_sink();
        ends.borrow_mut()
            .push((gone.path, rune::DragOutcome::Moved));
        stage.window.frame(0.02);
        if late {
            // Much later another program brings the same file.
            let away = stage.app().files.away.as_mut().unwrap();
            away.ended = away.ended.and_then(|ended| ended.checked_sub(LATE));
        }
        let into = stage.at(&stage.item("into"));
        let path = stage.path("a.txt");
        drop_own(&mut stage, path, into);
        settle(&mut stage);
        assert!(stage.is("into/a.txt"));
        assert_eq!(stage.is("a.txt"), late);
    }
}
