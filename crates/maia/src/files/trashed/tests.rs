use std::fs;
use std::time::{Duration, Instant};

use maia_config::Command;

use super::*;
use crate::tab::Moment;
use crate::tests::Stage;

fn look_in_trash(stage: &mut Stage) {
    let files = stage.app().engines.around.bin.front();
    let panel = stage.app().panels.active();
    stage
        .window
        .update(move |app, _| app.go(panel, Moment::new(files)));
    stage.rest();
}

fn thrown(stage: &mut Stage, name: &str) {
    stage.select(&[name]);
    stage.run(Command::Trash);
}

#[test]
fn what_only_the_system_does_with_the_trash_is_not_offered() {
    let mut stage = Stage::new(&["a.txt"]);
    for command in [Command::EmptyTrash, Command::RestoreTrash] {
        assert_eq!(command.is_here(), can::TRASH);
    }
    assert_eq!(stage.app().can(Command::EmptyTrash), can::TRASH);
}

#[test]
fn things_go_back_where_they_were_and_undo_takes_them_out_again() {
    if !can::TRASH {
        return;
    }
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    thrown(&mut stage, "a.txt");
    look_in_trash(&mut stage);
    stage.select(&["a.txt"]);
    stage.run(Command::RestoreTrash);
    assert!(stage.is("a.txt") && stage.names().is_empty());
    assert!(stage.shows("Restored a.txt"));
    stage.run(Command::Undo);
    assert!(!stage.is("a.txt"));
    assert_eq!(stage.app().engines.around.bin.list().len(), 1);
}

#[test]
fn a_place_that_is_taken_is_asked_about() {
    if !can::TRASH {
        return;
    }
    let mut stage = Stage::new(&["a.txt"]);
    thrown(&mut stage, "a.txt");
    fs::write(stage.path("a.txt"), "new").unwrap();
    look_in_trash(&mut stage);
    stage.select(&["a.txt"]);
    stage.run(Command::RestoreTrash);
    assert!(stage.shows("There is another “a.txt” in its place"));
    stage.click("ask/no");
    assert_eq!(fs::read(stage.path("a.txt")).unwrap(), b"new");
    // Return keeps both.
    stage.run(Command::RestoreTrash);
    stage.press("enter");
    assert_eq!(fs::read(stage.path("a.txt")).unwrap(), b"new");
    assert_eq!(fs::read(stage.path("a (1).txt")).unwrap(), b"a.txt");
    stage.run(Command::Undo);
    assert!(!stage.is("a (1).txt"));
}

#[test]
fn what_is_in_the_place_goes_to_the_trash_when_it_is_replaced() {
    if !can::TRASH {
        return;
    }
    let mut stage = Stage::new(&["a.txt"]);
    thrown(&mut stage, "a.txt");
    fs::write(stage.path("a.txt"), "new").unwrap();
    look_in_trash(&mut stage);
    stage.select(&["a.txt"]);
    stage.run(Command::RestoreTrash);
    stage.click("ask/0");
    assert_eq!(fs::read(stage.path("a.txt")).unwrap(), b"a.txt");
    let trash = stage.app().engines.around.bin.list();
    assert_eq!(fs::read(&trash[0].file).unwrap(), b"new");
    stage.run(Command::Undo);
    assert_eq!(fs::read(stage.path("a.txt")).unwrap(), b"new");
}

#[test]
fn two_of_one_name_get_a_name_each() {
    let mut stage = Stage::new(&["a.txt"]);
    let item = |file: &str| Item {
        file: file.into(),
        original: stage.path("a.txt"),
        deleted: None,
    };
    let names: Vec<_> = beside(vec![item("/1"), item("/2"), item("/3")])
        .into_iter()
        .map(|item| name(&item.original))
        .collect();
    assert_eq!(names, ["a (1).txt", "a (2).txt", "a (3).txt"]);
    stage.rest();
}

#[test]
fn the_trash_is_emptied_only_after_a_clear_yes() {
    if !can::TRASH {
        return;
    }
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let trash = stage.app().engines.around.bin.clone();
    stage.run(Command::EmptyTrash);
    assert!(stage.shows(concat!("Nothing is in ", the_bin!())));
    thrown(&mut stage, "a.txt");
    stage.run(Command::EmptyTrash);
    assert!(stage.shows("1 item will be deleted for good"));
    // Return does not do it.
    stage.press("enter");
    assert!(stage.app().over.dialog.is_none());
    assert_eq!(trash.list().len(), 1);
    stage.run(Command::EmptyTrash);
    stage.click("ask/0");
    assert_eq!(trash.list().len(), 0);
    assert!(stage.is("b.txt"));
}

#[test]
fn old_things_in_the_trash_go_when_the_window_opens() {
    if !can::TRASH {
        return;
    }
    let mut stage = Stage::new(&["old.txt", "new.txt"]);
    thrown(&mut stage, "old.txt");
    let info = stage.folder.path().join("trash/info/old.txt.trashinfo");
    let text = fs::read_to_string(&info).unwrap();
    let (before, _) = text.split_once("DeletionDate=").unwrap();
    fs::write(&info, format!("{before}DeletionDate=2020-01-01T10:00:00\n")).unwrap();
    stage.rest();
    thrown(&mut stage, "new.txt");
    let trash = stage.app().engines.around.bin.clone();
    assert_eq!(trash.list().len(), 2);
    stage.app().files.sweep = Sweep::default();
    stage.app().settings.trash_days = 30;
    stage.rest();
    let left = trash.list();
    assert_eq!(left.len(), 1);
    assert!(left[0].original.ends_with("new.txt"));
    assert!(stage.shows(concat!("Deleted 1 item that were in ", the_bin!())));
}

#[test]
fn a_new_number_of_days_stands_a_while_before_it_deletes() {
    let mut sweep = Sweep::default();
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    assert_eq!(sweep.wait(0, start), Some(Duration::ZERO));
    sweep.done = Some(0);
    assert_eq!(sweep.wait(0, start), None);
    assert_eq!(sweep.wait(9, start), Some(SETTLED));
    assert_eq!(sweep.wait(90, after(20)), Some(SETTLED));
    assert_eq!(sweep.wait(90, after(40)), Some(Duration::from_secs(10)));
    assert_eq!(sweep.wait(90, after(50)), Some(Duration::ZERO));
    // Back to what it was: nothing is deleted.
    assert_eq!(sweep.wait(0, after(60)), None);
    assert_eq!(sweep.wait(90, after(70)), Some(SETTLED));
}

#[test]
fn the_trash_says_where_things_were_and_since_when_they_are_there() {
    if !can::TRASH {
        return;
    }
    let mut stage = Stage::new(&["b.txt", "Letters/a.txt"]);
    thrown(&mut stage, "b.txt");
    look_in_trash(&mut stage);
    let from = |stage: &mut Stage, name: &str| {
        let file = stage.app().engines.around.bin.front().join(name);
        let known = &stage.app().engines.knowledge.trashed;
        let was = maia_base::work::lock(known).get(&file).cloned();
        was.map(|was| (was.original, was.deleted.is_some()))
    };
    let b = stage.path("b.txt");
    stage.comes_to("where b.txt was", |stage| {
        from(stage, "b.txt") == Some((b.clone(), true))
    });
    stage.run(Command::GroupDeleted);
    stage.sees("Today");
    // One that comes while the trash is on screen.
    let a = stage.path("Letters/a.txt");
    stage.app().engines.around.bin.put(&a).unwrap();
    stage.comes_to("where a.txt was", |stage| {
        from(stage, "a.txt") == Some((a.clone(), true))
    });
}
