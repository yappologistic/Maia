use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use maia_base::meant::Meant;
use maia_base::{Wake, the_bin, time};
use maia_fs::tags;
use maia_testkit::{Dice, cases};

use super::keep::{Keeper, encode};
use super::stack::{Entry, MOST};
use super::*;
use crate::fixture::{Fixture, has_mode, read, set_mode, tree, until, write};
use crate::job::Task;
use crate::job::clash::Conflict;
use crate::transfer::Transfer;

fn new(label: &str, kind: Kind) -> Record {
    Record::New(Change {
        label: label.into(),
        kind,
        left: Made::new(),
    })
}

#[test]
fn every_change_is_taken_back_and_done_again_and_taken_back() {
    let f = Fixture::new("undo");
    f.write("a.txt", "a");
    f.write("t.txt", "t");
    f.write("pic", "original");
    let pic = f.path("pic");
    let mut stack = Stack::default();
    let mut states = vec![f.tree()];
    f.done(
        Task::Rename(vec![(f.path("a.txt"), "b.txt".into())]),
        &mut stack,
    );
    states.push(f.tree());
    f.folder("to");
    let mut transfer = Transfer::new(vec![f.path("b.txt")], f.path("to"));
    f.done(Task::Copy(transfer.clone()), &mut stack);
    states.push(f.tree());
    transfer.otherwise = Conflict::Replace;
    f.done(Task::Move(transfer), &mut stack);
    states.push(f.tree());
    f.done(Task::Trash(vec![f.path("t.txt")]), &mut stack);
    states.push(f.tree());
    // Changed in place, as a picture that is turned.
    f.trash.put(&pic).unwrap();
    f.write("pic", "turned");
    stack.record(new("Rotate pic", Kind::Replaced(vec![pic])));
    states.push(f.tree());
    // The folder came between two of the changes.
    states[0].insert(3, "to/".into());
    states[1].insert(3, "to/".into());
    for state in &mut states {
        state.sort();
    }
    for _ in 0..2 {
        for state in states.iter().rev().skip(1) {
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(f.tree(), *state);
        }
        assert!(stack.next_undo().is_none());
        for state in states.iter().skip(1) {
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(f.tree(), *state);
        }
        assert!(stack.next_redo().is_none());
    }
}

#[test]
fn what_is_in_the_way_stays_and_the_rest_is_taken_back() {
    let f = Fixture::new("way");
    for name in ["a", "b"] {
        f.write(name, name);
    }
    let mut stack = Stack::default();
    let both = Transfer::new(vec![f.path("a"), f.path("b")], f.folder("to"));
    f.done(Task::Move(both), &mut stack);
    f.write("a", "someone else's");
    let outcome = f.undo(&mut stack);
    assert_eq!(outcome.problems.len(), 1);
    assert_eq!(outcome.changed.gone, [f.path("to/b")]);
    assert_eq!(f.tree(), ["a: someone else's", "b: b", "to/", "to/a: a"]);
    // Redo has only what Undo did.
    let expected = Kind::Move(vec![(f.path("b"), f.path("to/b"))]);
    assert_eq!(stack.next_redo().unwrap().kind, expected);
    // What is left waits for its place to be free.
    let left = Kind::Move(vec![(f.path("a"), f.path("to/a"))]);
    assert_eq!(stack.next_undo().unwrap().kind, left);
    assert!(stack.has_rest(false) && !stack.has_rest(true));
    fs::remove_file(f.path("a")).unwrap();
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), ["a: a", "b: b", "to/"]);
    assert!(stack.next_undo().is_none());
    // One that can't be done at all is tried twice, and then no longer in the way.
    f.run(Task::Delete(Meant::all([f.path("a")])));
    for is_left in [true, false] {
        assert_eq!(f.redo(&mut stack).problems.len(), 1);
        assert_eq!(stack.next_redo().unwrap().kind == left, is_left);
    }
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!(f.tree(), ["to/", "to/b: b"]);
    assert!(stack.next_redo().is_none());
}

#[test]
fn an_undo_that_was_cancelled_can_go_on() {
    let mut stack = Stack::default();
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    let (a, b) = (("/a".into(), "/to/a".into()), ("/b".into(), "/to/b".into()));
    for (all, done, rest) in [
        (
            Kind::Trashed(paths(&["/a", "/b"])),
            Some(Kind::Trashed(paths(&["/a"]))),
            Some(Kind::Trashed(paths(&["/b"]))),
        ),
        (
            Kind::Created(paths(&["/a"])),
            None,
            Some(Kind::Created(paths(&["/a"]))),
        ),
        (
            Kind::Copied(paths(&["/a", "/b"]), paths(&["/b"])),
            Some(Kind::Copied(paths(&["/b"]), paths(&["/b"]))),
            Some(Kind::Copied(paths(&["/a"]), vec![])),
        ),
        // All moved back, but what one had replaced did not come.
        (
            Kind::MovedOver(vec![a.clone()], paths(&["/to/a"])),
            Some(Kind::MovedOver(vec![a.clone()], vec![])),
            Some(Kind::MovedOver(vec![], paths(&["/to/a"]))),
        ),
        // The folder has something else in it by now.
        (
            Kind::Sorted(vec![a.clone(), b.clone()], paths(&["/to"])),
            Some(Kind::Sorted(vec![a, b], vec![])),
            None,
        ),
    ] {
        stack.record(new("It", all));
        stack.undo().unwrap();
        let done = done.map(|kind| Change {
            label: "It".into(),
            kind,
            left: Made::new(),
        });
        stack.record(Record::Undone(done));
        assert_eq!(stack.next_undo().map(|change| &change.kind), rest.as_ref());
        stack = Stack::default();
    }
}

#[test]
fn a_move_to_another_disk_is_taken_back_and_done_again() {
    let f = Fixture::new("far-undo");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    f.write("a.txt", "new a");
    f.write("box/inner.txt", "inner");
    write(&far.join("a.txt"), "old a");
    let mut transfer = Transfer::new(vec![f.path("a.txt"), f.path("box")], &far);
    transfer.otherwise = Conflict::Replace;
    let mut stack = Stack::default();
    let before = f.tree();
    f.done(Task::Move(transfer), &mut stack);
    for _ in 0..2 {
        assert_eq!(read(&far.join("a.txt")), "new a");
        assert!(far.join("box/inner.txt").exists() && f.tree().is_empty());
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), before);
        assert_eq!(read(&far.join("a.txt")), "old a");
        assert!(!far.join("box").exists());
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
}

#[test]
fn tags_go_back_unless_they_changed_since() {
    let f = Fixture::new("tags");
    let paths = ["a", "b"].map(|name| f.write(name, name));
    let named = |tags: &[&str]| tags.iter().map(ToString::to_string).collect::<Vec<_>>();
    tags::write(&paths[0], &named(&["red", "work"])).unwrap();
    tags::write(&paths[1], &named(&["changed since"])).unwrap();
    let change = |path: &PathBuf| (path.clone(), named(&[]), named(&["red", "work"]));
    let mut stack = Stack::default();
    stack.record(new(
        "Tag 2 items",
        Kind::Tagged(paths.iter().map(change).collect()),
    ));
    let outcome = f.undo(&mut stack);
    assert_eq!(outcome.problems.len(), 1);
    let read = |path: &PathBuf| tags::read(path);
    assert_eq!(read(&paths[0]), named(&[]));
    assert_eq!(read(&paths[1]), named(&["changed since"]));
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!(read(&paths[0]), named(&["red", "work"]));
}

#[test]
fn a_new_change_ends_redo_and_one_goes_at_a_time() {
    let mut stack = Stack::default();
    for n in 0..MOST + 20 {
        stack.record(new(&format!("Make {n}"), Kind::Created(vec!["/x".into()])));
    }
    let rows = rows(&stack);
    assert_eq!(rows.len(), MOST);
    assert_eq!(
        (rows[0].label.as_str(), rows[MOST - 1].label.as_str()),
        ("Make 119", "Make 20")
    );
    let undoing = stack.undo().unwrap();
    assert!(stack.is_under_way() && stack.undo().is_none() && stack.redo().is_none());
    stack.record(Record::Undone(Some(undoing.change)));
    assert_eq!(stack.next_redo().unwrap().label, "Make 119");
    stack.record(new(
        "Rename",
        Kind::Rename(vec![("/a".into(), "/b".into())]),
    ));
    assert!(stack.next_redo().is_none());
}

/// Nothing came of it, or only a part, while something else was done.
#[test]
fn what_is_put_back_goes_below_what_is_newer() {
    let f = Fixture::new("put-back");
    let labels = |stack: &Stack| -> Vec<String> {
        let label = |row: Row| format!("{}{}", if row.undone { "un" } else { "" }, row.label);
        rows(stack).into_iter().map(label).collect()
    };
    let made = |name: &str| {
        new(
            name,
            Kind::Created(vec![f.write(name, name), f.path("gone")]),
        )
    };
    let part = Change {
        label: "old".into(),
        kind: Kind::Created(vec![f.path("gone")]),
        left: Made::new(),
    };
    for record in [
        Record::Untried,
        Record::Undone(None),
        Record::Undone(Some(part)),
    ] {
        let _ = fs::remove_file(f.root().parent().unwrap().join("undo.json"));
        let mut stack = Stack::default();
        let mut keeper = kept(&f, &mut stack);
        stack.record(made("oldest"));
        stack.record(made("old"));
        assert!(stack.undo().is_some());
        stack.record(made("new"));
        stack.record(made("newest"));
        stack.record(record.clone());
        let mut expected = vec!["newest", "new", "old", "oldest"];
        if matches!(record, Record::Undone(Some(_))) {
            expected.insert(0, "unold");
        }
        assert_eq!(labels(&stack), expected, "{record:?}");
        assert!(!stack.has_rest(false), "the next one is another change");
        // Other windows and the next run have them in the same order.
        keeper.finish(&mut stack);
        let mut next = Stack::default();
        kept(&f, &mut next);
        expected.retain(|label| *label != "unold");
        assert_eq!(labels(&next), expected, "{record:?}");
    }
}

#[test]
fn what_waits_to_be_done_again_is_not_once_something_new_was_done() {
    let kind = || Kind::Created(vec!["/x".into(), "/y".into()]);
    let change = |label: &str| Change {
        label: label.into(),
        kind: kind(),
        left: Made::new(),
    };
    let new = [
        Record::New(change("new")),
        Record::Renewed(Some(change("new")), Made::new()),
    ];
    for new in new {
        for end in [Record::Untried, Record::Redone(None)] {
            let mut stack = Stack::default();
            stack.record(Record::New(change("old")));
            let undoing = stack.undo().unwrap();
            stack.record(Record::Undone(Some(undoing.change)));
            assert!(stack.redo().is_some());
            stack.record(new.clone());
            stack.record(end);
            assert!(!stack.is_under_way() && stack.next_redo().is_none());
            assert!(!stack.has_rest(true));
            assert_eq!(rows(&stack).len(), 1);
        }
    }
}

#[test]
fn the_history_has_redo_on_top_and_counts_the_steps() {
    let mut stack = Stack::default();
    for name in ["one", "two", "three"] {
        stack.record(new(name, Kind::Trashed(vec!["/a".into(), "/b".into()])));
    }
    for _ in 0..2 {
        let undoing = stack.undo().unwrap();
        stack.record(Record::Undone(Some(undoing.change)));
    }
    let rows = rows(&stack);
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, ["three", "two", "one"]);
    assert_eq!(
        rows[1].detail,
        concat!("Undone · Moved to ", the_bin!(), " · 2 items")
    );
    assert_eq!(
        rows[2].detail,
        concat!("Moved to ", the_bin!(), " · 2 items")
    );
    let clock = rows[2].clock("");
    assert!(clock.len() == 5 && clock.as_bytes()[2] == b':', "{clock}");
    assert_eq!(rows[2].clock("%Y").len(), 4);
    assert_eq!(steps_to(&stack, 0), Some((true, 2)));
    assert_eq!(steps_to(&stack, 1), Some((true, 1)));
    assert_eq!(steps_to(&stack, 2), Some((false, 1)));
    assert_eq!(steps_to(&stack, 3), None);
}

fn kept(f: &Fixture, stack: &mut Stack) -> Keeper {
    let mut keeper = Keeper::new(
        f.root().parent().unwrap().join("undo.json"),
        &f.trash,
        &Wake::none(),
    );
    until("the lists to be read", || {
        keeper.pump(stack);
        !keeper.is_loading()
    });
    keeper
}

#[test]
fn both_lists_outlast_a_restart() {
    let f = Fixture::new("restart");
    let mut stack = Stack::default();
    let mut keeper = kept(&f, &mut stack);
    f.write("a.txt", "a");
    f.write("c.txt", "c");
    f.write("over/c.txt", "old c");
    stack.record(new(
        "Gone",
        Kind::Move(vec![(f.path("x"), f.path("nowhere/x"))]),
    ));
    f.done(
        Task::Rename(vec![(f.path("a.txt"), "b.txt".into())]),
        &mut stack,
    );
    f.done(
        Task::NewFile(f.root().into(), "made.txt".into()),
        &mut stack,
    );
    let mut over = Transfer::new(vec![f.path("c.txt")], f.path("over"));
    over.otherwise = Conflict::Replace;
    f.done(Task::Copy(over), &mut stack);
    f.done(Task::Trash(vec![f.path("c.txt")]), &mut stack);
    assert!(f.undo(&mut stack).is_ok());
    keeper.finish(&mut stack);
    let path = f.root().parent().unwrap().join("undo.json");
    let written = fs::read(&path).unwrap();

    let mut stack = Stack::default();
    // Something done before the lists were read stays the newest.
    stack.record(new("Fresh", Kind::Created(vec![f.write("fresh", "f")])));
    kept(&f, &mut stack).finish(&mut stack);
    let labels: Vec<String> = rows(&stack).into_iter().map(|row| row.label).collect();
    let expected = [
        "Fresh",
        "Copy c.txt",
        "Create made.txt",
        "Rename a.txt to b.txt",
    ];
    assert_eq!(
        labels, expected,
        "without the one whose files are gone, nor Redo after a change"
    );

    // As if that had not been.
    fs::write(&path, written).unwrap();
    let mut stack = Stack::default();
    kept(&f, &mut stack);
    assert_eq!(
        stack.next_redo().unwrap().label,
        concat!("Move c.txt to ", the_bin!())
    );
    // Its original went to the trash in the very second the change was written down.
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(f.read("over/c.txt"), "old c");
    assert!(f.undo(&mut stack).is_ok() && f.undo(&mut stack).is_ok());
    assert!(f.path("a.txt").exists() && !f.path("made.txt").exists());
}

/// What a change threw away went there before it was written down. Undo looks for nothing later.
#[test]
fn a_change_made_at_the_very_end_of_a_second_is_as_late_after_a_restart() {
    let f = Fixture::new("second");
    let change = Change {
        label: "Copy c.txt".into(),
        kind: Kind::Created(vec![f.write("c.txt", "c")]),
        left: Made::new(),
    };
    let second = time::from_seconds(time::now());
    for nanos in [0, 500_000_000, 999_000_000, 999_500_000, 999_999_999] {
        let at = second + Duration::from_nanos(nanos);
        let undo = [Entry::new(change.clone(), at)].into();
        let written = encode(&undo, &VecDeque::new(), &[], usize::MAX);
        fs::write(f.root().parent().unwrap().join("undo.json"), written).unwrap();
        let mut stack = Stack::default();
        kept(&f, &mut stack);
        let read = stack.undo().unwrap().at;
        assert!(read >= at, "{nanos}: {read:?} is before {at:?}");
        assert_eq!(time::seconds(read), time::seconds(at));
    }
}

#[test]
fn windows_write_their_changes_to_one_file() {
    let f = Fixture::new("windows");
    let made = |name: &str| new(name, Kind::Created(vec![f.write(name, name)]));
    let labels = |stack: &Stack| -> Vec<String> {
        let label = |row: Row| format!("{}{}", if row.undone { "un" } else { "" }, row.label);
        rows(stack).into_iter().map(label).collect()
    };
    let mut before = Stack::default();
    let mut keeper = kept(&f, &mut before);
    before.record(made("old"));
    before.record(made("older"));
    keeper.finish(&mut before);

    let (mut a, mut b) = (Stack::default(), Stack::default());
    let (mut keep_a, mut keep_b) = (kept(&f, &mut a), kept(&f, &mut b));
    a.record(made("of a"));
    assert!(!keep_a.pump(&mut a));
    keep_a.finish(&mut a);
    b.record(made("of b"));
    keep_b.finish(&mut b);
    assert_eq!(labels(&a), ["of a", "older", "old"], "its own only");
    let mut next = Stack::default();
    kept(&f, &mut next);
    assert_eq!(labels(&next), ["of b", "of a", "older", "old"]);

    // One takes back what both have. The other can't any more, nor does it bring it back.
    for name in ["of a", "older"] {
        assert!(f.undo(&mut a).is_ok(), "{name}");
        assert!(!f.path(name).exists());
    }
    keep_a.finish(&mut a);
    keep_b.look();
    until("the other window to hear of it", || keep_b.pump(&mut b));
    assert_eq!(labels(&b), ["of b", "old"]);
    b.record(made("last"));
    keep_b.finish(&mut b);
    let mut next = Stack::default();
    kept(&f, &mut next);
    assert_eq!(
        labels(&next),
        ["unof a", "unolder", "last", "of b", "old"],
        "what was undone can be done again"
    );
}

#[test]
fn what_another_window_took_back_is_known_with_the_next_change() {
    let f = Fixture::new("late");
    let mut a = Stack::default();
    let mut keep_a = kept(&f, &mut a);
    a.record(new("Make x", Kind::Created(vec![f.write("x", "x")])));
    keep_a.finish(&mut a);
    let mut b = Stack::default();
    let mut keep_b = kept(&f, &mut b);
    assert!(f.undo(&mut a).is_ok());
    keep_a.finish(&mut a);
    // Nobody told this one that the file was written.
    b.record(new("Make y", Kind::Created(vec![f.write("y", "y")])));
    keep_b.finish(&mut b);
    assert!(keep_b.pump(&mut b));
    assert_eq!(rows(&b).len(), 1);
    let text = read(&f.root().parent().unwrap().join("undo.json"));
    let written: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written["undo"].as_array().unwrap().len(), 1);
}

#[test]
fn the_file_has_its_old_shape_and_what_is_broken_in_it_is_left_out() {
    let f = Fixture::new("shape");
    let file = f.root().parent().unwrap().join("undo.json");
    let there = f.write("b.txt", "b");
    // As it is written in JSON.
    let there = there.display().to_string().replace('\\', "\\\\");
    let now = time::now();
    let text = format!(
        r#"{{"undo":[
            {{"at":1000,"label":"Too old","kind":{{"Created":["{there}"]}}}},
            {{"at":{now},"label":"Move","kind":{{"MovedOver":[[["/no/b","{there}"]],["{there}"]]}}}},
            {{"at":{now},"label":"Unknown","kind":{{"Shredded":["{there}"]}}}},
            {{"at":"x"}},
            {{"at":{now},"label":"Tag","kind":{{"Tagged":[["{there}",["red"],[]]]}}}}
        ],"redo":[],"more":1}}"#
    );
    fs::write(&file, text).unwrap();
    let mut stack = Stack::default();
    let mut keeper = kept(&f, &mut stack);
    let labels: Vec<String> = rows(&stack).into_iter().map(|row| row.label).collect();
    assert_eq!(labels, ["Tag", "Move"]);
    stack.record(new(
        "Sync",
        Kind::Synced(vec!["/a".into()], vec![], vec!["/b".into()]),
    ));
    keeper.finish(&mut stack);
    let written: serde_json::Value = serde_json::from_str(&read(&file)).unwrap();
    assert_eq!(
        written["undo"][2]["kind"],
        serde_json::json!({"Synced": [["/a"], [], ["/b"]]})
    );
    assert!(written["undo"][2]["at"].is_i64());
    // Not JSON at all.
    fs::write(&file, "{").unwrap();
    let mut stack = Stack::default();
    kept(&f, &mut stack);
    assert_eq!(rows(&stack).len(), 0);
}

#[test]
fn done_again_only_what_was_replaced_the_first_time_is_replaced() {
    let f = Fixture::new("over-again");
    f.write("a", "new a");
    f.write("b", "new b");
    f.write("to/a", "old a");
    let mut transfer = Transfer::new(vec![f.path("a"), f.path("b")], f.path("to"));
    transfer.otherwise = Conflict::Replace;
    let mut stack = Stack::default();
    f.done(Task::Move(transfer), &mut stack);
    f.undo(&mut stack);
    // Nothing was in the way of this one then.
    f.write("to/b", "someone else's");
    let outcome = f.redo(&mut stack);
    assert_eq!(outcome.problems.len(), 1, "{:?}", outcome.problems);
    assert_eq!(
        f.tree(),
        ["b: new b", "to/", "to/a: new a", "to/b: someone else's"]
    );
}

/// By our clock. That of a disk goes in steps, and all of this fits in one or two.
#[test]
fn the_versions_of_a_file_are_told_apart_however_fast_undo_goes() {
    let f = Fixture::new("fast");
    versions_are_told_apart(&f, &f.path("pic"));
    if let Some((f, disk)) = Fixture::slow_clock("fast-steps") {
        versions_are_told_apart(&f, &disk.join("pic"));
    }
}

fn versions_are_told_apart(f: &Fixture, pic: &Path) {
    let mut stack = Stack::default();
    write(pic, "0");
    for turn in 1..5 {
        f.trash.put(pic).unwrap();
        write(pic, &turn.to_string());
        stack.record(new("Rotate", Kind::Replaced(vec![pic.to_owned()])));
    }
    for _ in 0..10 {
        for turn in (0..4).rev() {
            assert!(f.undo(&mut stack).is_ok());
            assert_eq!(read(pic), turn.to_string(), "undone");
        }
        for turn in 1..5 {
            assert!(f.redo(&mut stack).is_ok());
            assert_eq!(read(pic), turn.to_string(), "done again");
        }
    }
}
/// A list can show a folder and what is in it, as one with what was found does.
#[test]
fn what_left_a_folder_that_went_too_goes_back_into_it() {
    let f = Fixture::new("inside-out");
    for name in ["box/a.txt", "box/b.txt"] {
        f.write(name, name);
    }
    f.folder("to");
    let before = f.tree();
    let paths = vec![f.path("box/a.txt"), f.path("box")];
    let names = vec![
        (f.path("box/a.txt"), "c.txt".into()),
        (f.path("box"), "bag".into()),
    ];
    for task in [
        Task::Trash(paths.clone()),
        Task::Move(Transfer::new(paths, f.path("to"))),
        Task::Rename(names),
    ] {
        let mut stack = Stack::default();
        f.done(task, &mut stack);
        let after = f.tree();
        for _ in 0..2 {
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(f.tree(), before);
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(f.tree(), after);
        }
        assert!(f.undo(&mut stack).is_ok());
    }
}

/// A copy can bring a folder and then something more into it.
#[test]
fn a_copy_and_what_came_into_it_are_taken_back() {
    let f = Fixture::new("copied-into");
    f.write("one/box/a.txt", "one");
    f.write("two/box/a.txt", "two");
    f.folder("to");
    let before = f.tree();
    let mut both = Transfer::new(vec![f.path("one/box"), f.path("two/box")], f.path("to"));
    both.otherwise = Conflict::Merge;
    let mut stack = Stack::default();
    f.done(Task::Copy(both), &mut stack);
    let after = f.tree();
    assert!(
        after.contains(&"to/box/a (1).txt: two".to_owned()),
        "{after:?}"
    );
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(f.tree(), before);
    let outcome = f.redo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(f.tree(), after);
}

#[test]
fn a_folder_comes_back_before_what_left_it_earlier() {
    let f = Fixture::new("inner-first");
    f.write("box/a.txt", "a");
    f.write("box/b.txt", "b");
    assert!(f.run(Task::Trash(vec![f.path("box/a.txt")])).is_ok());
    assert!(f.run(Task::Trash(vec![f.path("box")])).is_ok());
    let mut items = f.trash.list();
    items.sort_by_key(|item| std::cmp::Reverse(item.original.clone()));
    let outcome = f.run(Task::Restore(items));
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(f.tree(), ["box/", "box/a.txt: a", "box/b.txt: b"]);
}

/// As in a list of what was found, where a file can come before the folder it is in. Another disk
/// makes no difference to what comes of it.
#[test]
fn a_file_and_then_its_folder_move_to_another_disk_as_on_one() {
    let f = Fixture::new("then-its-folder");
    let mut places = vec![f.folder("to")];
    places.extend(f.other_disk().map(|far| far.join("to")));
    for to in places {
        fs::create_dir_all(&to).unwrap();
        f.write("box/a.txt", "a");
        f.write("box/b.txt", "b");
        f.write("box/in/c.txt", "c");
        f.write("d.txt", "d");
        let before = f.tree();
        let names = ["box/in/c.txt", "d.txt", "box/a.txt", "box"];
        let sources = names.map(|name| f.path(name)).to_vec();
        let mut stack = Stack::default();
        f.done(Task::Move(Transfer::new(sources, &to)), &mut stack);
        for _ in 0..2 {
            assert!(!f.path("box").exists() && !f.path("d.txt").exists());
            let there = [
                "a.txt: a",
                "box/",
                "box/b.txt: b",
                "box/in/",
                "c.txt: c",
                "d.txt: d",
            ];
            assert_eq!(tree(&to), there);
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(f.tree(), before);
            assert_eq!(tree(&to), [""; 0]);
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
        }
    }
}

#[test]
fn two_folders_that_became_one_on_another_disk_come_back_as_two() {
    let f = Fixture::new("two-far");
    let Some(far) = f.other_disk() else {
        return;
    };
    f.write("one/box/a.txt", "a");
    f.write("two/box/b.txt", "b");
    let before = f.tree();
    let sources = vec![f.path("one/box"), f.path("two/box")];
    let mut both = Transfer::new(sources, far.join("to"));
    fs::create_dir(far.join("to")).unwrap();
    both.otherwise = Conflict::Merge;
    let mut stack = Stack::default();
    f.done(Task::Move(both), &mut stack);
    let outcome = f.undo(&mut stack);
    assert_eq!(f.tree(), before, "{:?}", outcome.problems);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert!(!far.join("to/box").exists());
}

/// It is back under another time in the trash each time, and still what the first change meant.
#[test]
fn what_was_put_back_and_went_again_is_found_by_the_change_before() {
    let f = Fixture::new("went-again");
    let path = f.write("a.txt", "first");
    let mut stack = Stack::default();
    f.done(Task::Trash(vec![path]), &mut stack);
    // Another one of that name comes and goes, which is not the one that is looked for.
    f.done(Task::NewFile(f.root().into(), "a.txt".into()), &mut stack);
    f.undo(&mut stack);
    let first = |item: &crate::Item| read(&item.file) == "first";
    let items = f.trash.list().into_iter().filter(first).collect();
    f.done(Task::Restore(items), &mut stack);
    for _ in 0..3 {
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), [""; 0]);
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.read("a.txt"), "first");
        f.redo(&mut stack);
        assert_eq!(f.tree(), [""; 0]);
        f.redo(&mut stack);
        assert_eq!(f.read("a.txt"), "first");
    }
}

#[test]
fn folders_that_became_one_come_back_empty_ones_too_and_as_private_as_they_were() {
    let f = Fixture::new("merged");
    let mut places = vec![f.folder("to")];
    places.extend(f.other_disk().map(|far| far.join("to")));
    for to in places {
        fs::create_dir_all(to.join("box/empty")).unwrap();
        f.write("box/keys/a.txt", "a");
        write(&to.join("box/keys/b.txt"), "b");
        f.folder("box/empty");
        set_mode(&f.path("box/keys"), 0o700);
        set_mode(&f.path("box/empty"), 0o755);
        let states = |f: &Fixture| (f.tree(), tree(&to));
        let before = states(&f);
        let mut merged = Transfer::new(vec![f.path("box")], &to);
        merged.otherwise = Conflict::Merge;
        let mut stack = Stack::default();
        f.done(Task::Move(merged), &mut stack);
        let after = states(&f);
        assert!(!f.path("box").exists());
        for _ in 0..2 {
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(states(&f), before);
            assert!(has_mode(&f.path("box/keys"), 0o700));
            assert!(has_mode(&f.path("box/empty"), 0o755));
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(states(&f), after);
        }
    }
}

#[test]
fn what_took_the_place_of_the_folder_it_was_in_goes_back_into_it() {
    let f = Fixture::new("own-folder");
    f.write("photos/photos/a.jpg", "a");
    f.write("photos/notes.txt", "notes");
    let before = f.tree();
    let mut out = Transfer::new(vec![f.path("photos/photos")], f.root());
    out.otherwise = Conflict::Replace;
    let mut stack = Stack::default();
    if cfg!(windows) {
        // A folder that is worked in is held there, and so is the one that would have to go.
        let outcome = f.run(Task::Move(out));
        assert!(
            outcome.problems[0]
                .to_string()
                .contains("the folder it is in")
        );
        assert!(outcome.record.is_none());
        assert_eq!(f.tree(), before);
        return;
    }
    f.done(Task::Move(out), &mut stack);
    for _ in 0..2 {
        assert_eq!(f.tree(), ["photos/", "photos/a.jpg: a"]);
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), before);
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
}

#[test]
fn what_goes_back_to_another_disk_is_out_of_the_way_of_what_was_there() {
    let f = Fixture::new("out-of-the-way");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    f.write("b.txt", "near");
    write(&far.join("b.txt"), "far");
    let before = (f.tree(), tree(&far));
    let mut both = Transfer::new(vec![far.join("b.txt"), f.path("b.txt")], &far);
    both.decided = [(far.join("b.txt"), Conflict::Rename("old.txt".into()))].into();
    let mut stack = Stack::default();
    f.done(Task::Move(both), &mut stack);
    let after = (f.tree(), tree(&far));
    assert_eq!(after.1, ["b.txt: near", "old.txt: far"]);
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!((f.tree(), tree(&far)), before);
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!((f.tree(), tree(&far)), after);
}

/// Each way to make something, with what there is of it afterwards.
fn makings(f: &Fixture) -> Vec<(Task, &'static str)> {
    let into = f.folder("into");
    f.write("a.txt", "a");
    let thrown = f.write("back.txt", "back");
    assert!(f.run(Task::Trash(vec![thrown])).is_ok());
    let zip = Task::Compress {
        sources: vec![f.write("in.txt", "in the archive")],
        to: f.path("made.zip"),
        level: crate::archive::Level::Fast,
        password: None,
    };
    assert!(f.run(zip).is_ok());
    vec![
        (
            Task::Copy(Transfer::new(vec![f.path("a.txt")], &into)),
            "into/a.txt",
        ),
        (
            Task::NewFile(into.clone(), "new.txt".into()),
            "into/new.txt",
        ),
        (
            Task::Extract {
                archive: f.path("made.zip"),
                paths: Vec::new(),
                into,
            },
            "into/in.txt",
        ),
        (Task::Restore(f.trash.list()), "back.txt"),
    ]
}

#[test]
fn undo_leaves_what_was_worked_on_or_put_there_since() {
    for replaced in [false, true] {
        let f = Fixture::new("since");
        for (task, made) in makings(&f) {
            let mut stack = Stack::default();
            f.done(task, &mut stack);
            if replaced {
                fs::remove_file(f.path(made)).unwrap();
            }
            f.write(made, "a day of work");
            let thrown = f.trash.list().len();
            // Tried once more, and then it is not in the way of what is older.
            for _ in 0..2 {
                let outcome = f.undo(&mut stack);
                let said = outcome.problems.iter().map(ToString::to_string);
                let said = said.collect::<String>();
                assert!(said.contains("left where it is"), "{made}: {said}");
                assert_eq!(f.read(made), "a day of work");
                assert_eq!(f.trash.list().len(), thrown, "{made}");
            }
            assert!(stack.next_undo().is_none() && stack.next_redo().is_none());
        }
    }
}

#[test]
fn undo_takes_back_what_nobody_touched_and_a_folder_with_more_in_it() {
    let f = Fixture::new("untouched");
    for (task, made) in makings(&f) {
        let mut stack = Stack::default();
        f.done(task, &mut stack);
        for _ in 0..2 {
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert!(!f.path(made).exists());
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert!(f.path(made).exists());
        }
    }
    let mut stack = Stack::default();
    f.done(Task::NewFolder(f.root().into(), "box".into()), &mut stack);
    f.write("box/theirs.txt", "theirs");
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert!(!f.path("box").exists());
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!(f.read("box/theirs.txt"), "theirs");
}

#[test]
fn redo_does_not_throw_away_what_came_since() {
    let f = Fixture::new("redo-since");
    let gone = f.write("a.txt", "old");
    let mut stack = Stack::default();
    f.done(Task::Trash(vec![gone]), &mut stack);
    assert!(f.undo(&mut stack).is_ok());
    f.write("a.txt", "a day of work");
    assert!(!f.redo(&mut stack).is_ok());
    assert_eq!(f.read("a.txt"), "a day of work");
}

#[test]
fn what_was_made_is_still_known_after_a_restart() {
    let f = Fixture::new("known-after");
    let mut stack = Stack::default();
    let mut keeper = kept(&f, &mut stack);
    let from = f.write("a.txt", "a");
    let into = f.folder("into");
    f.write("into/a.txt", "before");
    let mut over = Transfer::new(vec![from], &into);
    over.otherwise = Conflict::Replace;
    f.done(Task::Copy(over), &mut stack);
    f.done(Task::NewFile(into, "new.txt".into()), &mut stack);
    keeper.finish(&mut stack);

    let mut stack = Stack::default();
    let _keeper = kept(&f, &mut stack);
    f.write("into/a.txt", "a day of work");
    assert!(f.undo(&mut stack).is_ok(), "nobody touched the new one");
    assert!(!f.undo(&mut stack).is_ok());
    assert_eq!(f.read("into/a.txt"), "a day of work");
}

#[test]
fn a_large_copy_and_what_was_before_it_outlast_a_restart() {
    let f = Fixture::new("large-restart");
    let mut stack = Stack::default();
    let mut keeper = kept(&f, &mut stack);
    stack.record(new("Older", Kind::Created(vec![f.write("older.txt", "a")])));
    let made: Vec<PathBuf> = (0..60_000).map(|n| f.path(&format!("{n}.txt"))).collect();
    let version = Version::of(&f.write("0.txt", "one of them")).unwrap();
    let left = made.iter().map(|path| (path.clone(), version)).collect();
    stack.record(Record::New(Change {
        label: "Copy".into(),
        kind: Kind::Copied(made, Vec::new()),
        left,
    }));
    keeper.finish(&mut stack);

    let mut stack = Stack::default();
    let _keeper = kept(&f, &mut stack);
    let labels: Vec<String> = rows(&stack).into_iter().map(|row| row.label).collect();
    assert_eq!(labels, ["Copy", "Older"]);
    // What they looked like is not forgotten either.
    assert_eq!(stack.next_undo().unwrap().left.len(), 60_000);
}

#[test]
fn the_file_of_the_lists_is_never_longer_than_what_is_read() {
    let f = Fixture::new("long-paths");
    let version = Version::of(&f.write("a.txt", "a")).unwrap();
    let entry = |label: &str, count: usize| {
        let long = f.path(&"long/".repeat(50));
        let made: Vec<PathBuf> = (0..count).map(|n| long.join(n.to_string())).collect();
        let change = Change {
            label: label.into(),
            left: made.iter().map(|path| (path.clone(), version)).collect(),
            kind: Kind::Copied(made, Vec::new()),
        };
        Entry::new(change, SystemTime::now())
    };
    let undo = [("oldest", 9), ("older", 9), ("large", 400), ("newest", 9)];
    let undo = undo.map(|(label, count)| entry(label, count)).into();
    let redo = [entry("undone", 9)].into();
    // The changes that are kept of both lists, and those of which it is known how each was left.
    let kept = |most: usize| {
        let bytes = encode(&undo, &redo, &[u64::MAX; 9], most);
        assert!(bytes.len() <= most, "{} of {most}", bytes.len());
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["gone"].as_array().unwrap().len(), 9);
        let lines = ["undo", "redo"].map(|list| saved[list].as_array().unwrap().clone());
        let labels = |with: bool| {
            let lines = lines.iter().flatten();
            let lines = lines.filter(|line| !with || line.get("left").is_some());
            let labels = lines.map(|line| line["label"].as_str().unwrap());
            labels.collect::<Vec<_>>().join(" ")
        };
        (labels(false), labels(true))
    };
    let all = "oldest older large newest undone";
    let whole = encode(&undo, &redo, &[], usize::MAX).len();
    assert_eq!(kept(whole * 3), (all.into(), all.into()));
    let but_large = "oldest older newest undone".to_owned();
    assert_eq!(kept(whole), (all.into(), but_large));
    // A large one that leaves room enough costs the older ones nothing.
    assert_eq!(kept(whole * 19 / 10), (all.into(), all.into()));
    // Undo of one before the gap could take the wrong files.
    let after_large = "newest undone".to_owned();
    assert_eq!(kept(whole / 4), (after_large.clone(), after_large));
    for most in (300..whole).step_by(997) {
        kept(most);
    }
}

/// Undo and Redo of it, each twice, and all is as it was each time.
fn goes_both_ways(f: &Fixture, task: Task) {
    let before = f.tree();
    let mut stack = Stack::default();
    f.done(task, &mut stack);
    let after = f.tree();
    for _ in 0..2 {
        let outcome = f.undo(&mut stack);
        assert_eq!(f.tree(), before, "{:?}", outcome.problems);
        assert!(outcome.is_ok() && stack.next_undo().is_none());
        let outcome = f.redo(&mut stack);
        assert_eq!(f.tree(), after, "{:?}", outcome.problems);
        assert!(outcome.is_ok() && stack.next_redo().is_none());
    }
}

#[test]
fn what_was_in_a_folder_goes_back_into_it_after_another_took_its_place() {
    let f = Fixture::new("into-the-old");
    f.write("into/box/a.txt", "a");
    f.write("into/box/b.txt", "b");
    f.write("from/box/c.txt", "c");
    let sources = vec![f.path("into/box/a.txt"), f.path("from/box")];
    let mut over = Transfer::new(sources, f.path("into"));
    over.otherwise = Conflict::Replace;
    goes_both_ways(&f, Task::Move(over));
}

#[test]
fn a_folder_that_tidying_made_makes_way_for_the_file_of_that_name() {
    let f = Fixture::new("name-of-a-file");
    f.write("notes", "no kind");
    f.write("a.txt", "a");
    let moves = vec![
        (f.path("notes"), f.path("others")),
        (f.path("a.txt"), f.path("notes")),
    ];
    goes_both_ways(
        &f,
        Task::Sort {
            moves,
            what: "it".into(),
        },
    );
}

/// It is a new folder there each time, with another date once something left it.
#[test]
fn a_folder_that_was_on_another_disk_meanwhile_is_still_the_one() {
    let f = Fixture::new("still-the-one");
    let Some(far) = f.other_disk() else {
        return;
    };
    f.write("box/a.txt", "a");
    f.write("box/b.txt", "b");
    let mut stack = Stack::default();
    f.done(Task::Trash(vec![f.path("box/a.txt")]), &mut stack);
    f.done(
        Task::Move(Transfer::new(vec![f.path("box")], far)),
        &mut stack,
    );
    f.done(Task::Trash(vec![far.join("box")]), &mut stack);
    for _ in 0..2 {
        for _ in 0..3 {
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
        }
        assert_eq!(f.tree(), ["box/", "box/a.txt: a", "box/b.txt: b"]);
        for _ in 0..3 {
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
        }
    }
    // A file is no folder, whoever put it there.
    assert!(f.undo(&mut stack).is_ok());
    fs::rename(far.join("box"), far.join("away")).unwrap();
    write(&far.join("box"), "a day of work");
    assert!(!f.redo(&mut stack).is_ok());
    assert_eq!(read(&far.join("box")), "a day of work");
}

#[test]
fn what_took_the_place_of_its_folder_and_went_on_comes_back() {
    let f = Fixture::new("went-on");
    f.write("photos/photos", "a");
    f.write("photos/notes.txt", "notes");
    let sources = vec![f.path("photos/photos"), f.path("photos")];
    let mut on = Transfer::new(sources, f.root());
    on.decided = [
        (f.path("photos/photos"), Conflict::Replace),
        (f.path("photos"), Conflict::Rename("other".into())),
    ]
    .into();
    if cfg!(windows) {
        // The folder that it is in is held there.
        return;
    }
    goes_both_ways(&f, Task::Move(on));
}

/// Things that move out of a folder together with the one that takes its place.
fn out_of_what_goes(f: &Fixture, sources: &[&str]) -> Task {
    f.write("photos/photos/a.jpg", "a");
    f.write("photos/photos/notes.txt", "of the new one");
    f.write("photos/notes.txt", "notes");
    f.write("photos/more/b.txt", "b");
    f.write("photos/other.txt", "other");
    f.write("else/c.txt", "c");
    f.write("more/d.txt", "d");
    let sources = sources.iter().map(|source| f.path(source)).collect();
    let mut out = Transfer::new(sources, f.root());
    out.otherwise = Conflict::Replace;
    out.decided = [(f.path("photos/more"), Conflict::Merge)].into();
    Task::Move(out)
}

#[test]
fn what_left_a_folder_whose_place_was_taken_goes_back_into_that_one() {
    let f = Fixture::new("left-the-old");
    let task = out_of_what_goes(&f, &["photos/photos", "photos/notes.txt", "photos/more"]);
    if cfg!(windows) {
        // The folder that they are in is held there.
        return;
    }
    goes_both_ways(&f, task);
    assert_eq!(f.read("notes.txt"), "notes");
}

#[test]
fn what_was_in_a_folder_is_not_taken_from_the_one_in_its_place() {
    let f = Fixture::new("not-the-new");
    let task = out_of_what_goes(&f, &["photos/photos", "else/c.txt", "photos/notes.txt"]);
    if cfg!(windows) {
        return;
    }
    let before = f.tree();
    let mut stack = Stack::default();
    let outcome = f.run(task);
    assert_eq!(outcome.problems.len(), 1, "{:?}", outcome.problems);
    assert_eq!(outcome.problems[0].path, f.path("photos/notes.txt"));
    assert_eq!(f.read("photos/notes.txt"), "of the new one");
    assert!(!f.path("notes.txt").exists());
    stack.record(outcome.record.unwrap());
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(f.tree(), before);
}

#[test]
fn a_link_is_what_was_made_and_not_what_it_leads_to() {
    let f = Fixture::new("made-a-link");
    let to = f.write("a.txt", "a");
    if !maia_testkit::link(&to, &f.path("link")) {
        return;
    }
    let mut stack = Stack::default();
    let copy = Transfer::new(vec![f.path("link")], f.folder("into"));
    f.done(Task::Copy(copy), &mut stack);
    f.write("a.txt", "a day of work");
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert!(f.path("into/link").symlink_metadata().is_err());
    assert_eq!(f.read("a.txt"), "a day of work");
}

/// A folder on a disk that takes "a" and "A" for one: a made-up one, or that of the system.
fn without_case(name: &str) -> Option<(Fixture, PathBuf)> {
    if cfg!(target_os = "linux") {
        return Fixture::caseless(name);
    }
    let f = Fixture::new(name);
    let root = f.root().to_path_buf();
    Some((f, root))
}

/// Everything below `disk` but its trash, with small letters only.
fn told_without_case(disk: &Path) -> Vec<String> {
    let lines = tree(disk).into_iter().map(|line| line.to_lowercase());
    let mut lines: Vec<_> = lines.filter(|line| !line.starts_with(".trash")).collect();
    lines.sort();
    lines
}

#[test]
fn a_folder_replaced_under_another_spelling_is_there_before_what_goes_back_into_it() {
    for sources in [
        ["Box/a", "from/box"].as_slice(),
        &["Box/box"],
        &["Box/a", "Box/box"],
    ] {
        let Some((f, disk)) = without_case("other-spelling") else {
            return;
        };
        for name in ["Box/a", "Box/keep", "Box/box/new", "from/box/new"] {
            write(&disk.join(name), name);
        }
        let before = told_without_case(&disk);
        let is_inside = sources.contains(&"Box/box");
        let sources = sources.iter().map(|name| disk.join(name)).collect();
        let mut stack = Stack::default();
        let mut task = Transfer::new(sources, disk.clone());
        task.otherwise = Conflict::Replace;
        if cfg!(windows) && is_inside {
            // The folder that is worked in is held there, and would have to go.
            let outcome = f.run(Task::Move(task));
            let why = outcome.problems[0].to_string();
            assert!(why.contains("the folder it is in"), "{why}");
            assert!(disk.join("Box/box/new").exists() && disk.join("Box/keep").exists());
            continue;
        }
        let outcome = f.done(Task::Move(task), &mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        let after = told_without_case(&disk);
        for _ in 0..2 {
            let outcome = f.undo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(told_without_case(&disk), before);
            let outcome = f.redo(&mut stack);
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            assert_eq!(told_without_case(&disk), after);
        }
    }
}

#[test]
fn a_folder_that_tidying_made_makes_way_for_a_file_of_another_spelling() {
    let Some((f, disk)) = without_case("tidied-spelling") else {
        return;
    };
    for name in ["notes", "a.txt"] {
        write(&disk.join(name), name);
    }
    let before = told_without_case(&disk);
    let moves = [("notes", "others"), ("a.txt", "Notes")];
    let moves = moves.map(|(from, to)| (disk.join(from), disk.join(to)));
    let task = Task::Sort {
        moves: moves.to_vec(),
        what: "it".into(),
    };
    let mut stack = Stack::default();
    assert!(f.done(task, &mut stack).is_ok());
    let after = told_without_case(&disk);
    for _ in 0..2 {
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(told_without_case(&disk), before);
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(told_without_case(&disk), after);
    }
}

#[test]
fn what_went_into_a_folder_that_was_replaced_then_comes_out_of_it_again() {
    let f = Fixture::new("into-the-replaced");
    for name in ["box/A/note", "A/note", "A/keep", "other/A"] {
        f.write(name, name);
    }
    let sources = vec![f.path("box/A"), f.path("other/A")];
    let mut task = Transfer::new(sources, f.root());
    task.otherwise = Conflict::Replace;
    task.decided.insert(f.path("box/A"), Conflict::Merge);
    let before = f.tree();
    let mut stack = Stack::default();
    assert!(f.done(Task::Move(task), &mut stack).is_ok());
    let after = f.tree();
    for _ in 0..2 {
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), before);
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), after);
    }
}

/// The older one comes back with the name of the newer: the trash knows no other.
#[test]
fn a_folder_that_came_back_with_another_spelling_hides_nothing_from_the_changes_before() {
    let Some((f, disk)) = without_case("came-back-alike") else {
        return;
    };
    for name in ["Box/note", "Box/keep", "from/box/new"] {
        write(&disk.join(name), name);
    }
    let before = told_without_case(&disk);
    let mut stack = Stack::default();
    f.done(Task::Trash(vec![disk.join("Box/note")]), &mut stack);
    f.done(Task::Restore(f.trash.list()), &mut stack);
    let mut over = Transfer::new(vec![disk.join("from/box")], disk.clone());
    over.otherwise = Conflict::Replace;
    f.done(Task::Move(over), &mut stack);
    for _ in 0..3 {
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
    assert_eq!(told_without_case(&disk), before);
    for _ in 0..3 {
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
}

#[test]
fn what_replaced_something_from_another_disk_and_went_on_comes_back() {
    let f = Fixture::new("far-went-on");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    write(&far.join("a.txt"), "far");
    f.write("a.txt", "near");
    let mut on = Transfer::new(vec![far.join("a.txt"), f.path("a.txt")], f.root());
    on.decided = [
        (far.join("a.txt"), Conflict::Replace),
        (f.path("a.txt"), Conflict::Rename("other.txt".into())),
    ]
    .into();
    goes_both_ways(&f, Task::Move(on));
    assert_eq!(tree(&far), Vec::<String>::new());
}

#[test]
fn two_of_one_name_that_came_back_one_over_the_other_go_again() {
    let f = Fixture::new("two-over");
    let mut stack = Stack::default();
    for text in ["one", "two"] {
        f.write("a.txt", text);
        f.done(Task::Trash(vec![f.path("a.txt")]), &mut stack);
    }
    f.write("a.txt", "three");
    let items = f.trash.list();
    assert_eq!(items.len(), 2);
    goes_both_ways(&f, Task::RestoreOver(items));
}

#[test]
fn what_came_to_one_place_after_another_had_gone_on_replaced_nothing() {
    let f = Fixture::new("one-after-another");
    f.write("a", "a");
    f.write("b/a", "a in b");
    f.write("b/b", "b in b");
    let sources = ["b/b", "b/a", "b", "a"].map(|name| f.path(name));
    let mut round = Transfer::new(sources.into(), f.root());
    round.otherwise = Conflict::Replace;
    round.decided = [
        (f.path("b"), Conflict::Rename("a".into())),
        (f.path("a"), Conflict::Rename("b".into())),
    ]
    .into();
    if cfg!(windows) {
        // The folder that they are in is held there.
        return;
    }
    if cfg!(target_os = "macos") {
        // The system is given a path, and that of what is in a folder in the Trash is another by
        // now: the one that would replace something stays, and that too.
        let before = f.tree();
        let outcome = f.run(Task::Move(round));
        let problems = &outcome.problems;
        assert!(
            problems.len() == 1 && problems[0].text.contains("left alone"),
            "{problems:?}"
        );
        assert_eq!(f.tree(), ["a (1): b in b", "b: a"]);
        let mut stack = Stack::default();
        stack.record(outcome.record.unwrap());
        assert!(f.undo(&mut stack).is_ok());
        assert_eq!(f.tree(), before);
        return;
    }
    goes_both_ways(&f, Task::Move(round));
}

/// Files and folders in `folder`, all of a few names, `depth` folders deep at most.
fn alike(folder: &Path, depth: usize, all: &mut Vec<PathBuf>, dice: &mut Dice) {
    for name in ["a", "b", "c"] {
        let path = folder.join(name);
        match dice.below(4) {
            0 => continue,
            1 => write(&path, &format!("this was {}", all.len())),
            _ if depth == 0 => write(&path, &format!("this was {}", all.len())),
            _ => {
                fs::create_dir(&path).unwrap();
                alike(&path, depth - 1, all, dice);
            }
        }
        all.push(path);
    }
}

#[test]
fn what_moves_in_the_way_of_each_other_goes_back() {
    cases(100, |dice| {
        let f = Fixture::new("alike");
        let mut tops = vec![f.root().to_path_buf()];
        tops.extend(f.far.clone().filter(|_| dice.once_in(2)));
        let mut all = Vec::new();
        for top in &tops {
            alike(top, 2, &mut all, dice);
        }
        if all.is_empty() {
            return;
        }
        let folders = all.iter().filter(|path| path.is_dir());
        let folders: Vec<PathBuf> = folders.chain(&tops).cloned().collect();
        let into = dice.one_of(&folders).clone();
        let mut sources = Vec::new();
        for _ in 0..=1 + dice.below(4) {
            let one = dice.one_of(&all);
            if !into.starts_with(one) {
                sources.push(one.clone());
            }
        }
        let mostly = dice.one_of(&[Conflict::Merge, Conflict::Replace]).clone();
        let mut task = Transfer::new(sources.clone(), into);
        for one in sources {
            let answer = match dice.below(6) {
                0 => Conflict::KeepBoth,
                1 => Conflict::Rename((*dice.one_of(&["a", "b", "d"])).into()),
                2 => Conflict::Replace,
                _ => mostly.clone(),
            };
            task.decided.insert(one, answer);
        }
        // Without the trash of the other disk.
        let ours = |name: &String| name.starts_with(['a', 'b', 'c', 'd']);
        let look = || {
            let trees = tops.iter().map(|top| tree(top));
            let trees = trees.map(|tree| tree.into_iter().filter(ours).collect());
            trees.collect::<Vec<Vec<String>>>()
        };
        let (before, mut stack) = (look(), Stack::default());
        let said = format!("{task:?}");
        let Some(record) = f.run(Task::Move(task)).record else {
            return;
        };
        stack.record(record);
        let after = look();
        for _ in 0..2 {
            let what = format!("{said}\n{:?}", stack.next_undo());
            let outcome = f.undo(&mut stack);
            assert_eq!(look(), before, "{what}\n{:?}", outcome.problems);
            assert!(outcome.is_ok(), "{what}\n{:?}", outcome.problems);
            let outcome = f.redo(&mut stack);
            assert_eq!(look(), after, "{what}\n{:?}", outcome.problems);
            assert!(outcome.is_ok(), "{what}\n{:?}", outcome.problems);
        }
    });
}

#[test]
fn folders_of_two_disks_that_became_one_are_two_again() {
    let f = Fixture::new("two-disks");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    f.write("trip/a.jpg", "a");
    write(&far.join("trip/b.jpg"), "b");
    fs::create_dir(far.join("all")).unwrap();
    let mut both = Transfer::new(vec![f.path("trip"), far.join("trip")], far.join("all"));
    both.otherwise = Conflict::Merge;
    let mut stack = Stack::default();
    f.done(Task::Move(both), &mut stack);
    for _ in 0..2 {
        assert_eq!(read(&far.join("all/trip/a.jpg")), "a");
        assert_eq!(read(&far.join("all/trip/b.jpg")), "b");
        assert!(!f.path("trip").exists() && !far.join("trip").exists());
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), ["trip/", "trip/a.jpg: a"]);
        assert_eq!(tree(&far.join("trip")), ["b.jpg: b"]);
        assert_eq!(tree(&far.join("all")), Vec::<String>::new());
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
}

/// Moves `sources` into the folder of the fixture, each with its answer, and takes that back and
/// does it again.
fn all_up(f: &Fixture, sources: &[(PathBuf, Conflict)]) {
    let paths = sources.iter().map(|(path, _)| path.clone()).collect();
    let mut up = Transfer::new(paths, f.root());
    up.decided = sources.iter().cloned().collect();
    goes_both_ways(f, Task::Move(up));
}

#[test]
fn two_folders_that_differ_only_in_case_are_two() {
    let f = Fixture::new("two-by-case");
    f.write("trip", "a file");
    if f.path("Trip").exists() {
        return;
    }
    for name in ["Trip/trip", "Trip/Trip", "Trip/z"] {
        f.write(name, name);
    }
    let sources = ["Trip/trip", "Trip/Trip"].map(|name| (f.path(name), Conflict::Replace));
    all_up(&f, &sources);
}

#[test]
fn what_came_under_another_spelling_is_not_replaced() {
    let Some((f, disk)) = without_case("came-otherwise") else {
        return;
    };
    for name in ["trip/old.txt", "x/Trip/f.txt", "y/trip/f.txt"] {
        write(&disk.join(name), name);
    }
    let before = told_without_case(&disk);
    let sources = vec![disk.join("x/Trip"), disk.join("y/trip")];
    let mut both = Transfer::new(sources, &disk);
    both.decided = [
        (disk.join("x/Trip"), Conflict::Replace),
        (disk.join("y/trip"), Conflict::Merge),
    ]
    .into();
    let mut stack = Stack::default();
    f.done(Task::Move(both), &mut stack);
    let after = told_without_case(&disk);
    assert_eq!(read(&disk.join("trip/f.txt")), "x/Trip/f.txt");
    assert_eq!(read(&disk.join("trip/f (1).txt")), "y/trip/f.txt");
    for _ in 0..2 {
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(told_without_case(&disk), before);
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(told_without_case(&disk), after);
    }
}

#[test]
fn a_replaced_folder_is_back_before_the_empty_one_that_was_in_it() {
    let f = Fixture::new("empty-in-replaced");
    f.write("photos/a.jpg", "a");
    f.folder("photos/photos");
    f.write("new/photos/b.jpg", "b");
    let sources = [
        (f.path("photos/photos"), Conflict::Merge),
        (f.path("new/photos"), Conflict::Replace),
    ];
    all_up(&f, &sources);
}

#[test]
fn a_folder_that_came_and_then_became_one_with_another_leaves_the_place() {
    let f = Fixture::new("came-and-merged");
    f.write("c/c", "a file");
    f.write("new/c/c/c", "far down");
    let sources = [
        (f.path("new/c"), Conflict::Merge),
        (f.path("c/c"), Conflict::Merge),
    ];
    all_up(&f, &sources);
}

#[test]
fn an_empty_folder_moves_again_though_a_later_one_became_one_with_another() {
    let f = Fixture::new("empty-moves");
    f.folder("z/m/k");
    f.folder("m/k");
    f.write("new/z/m/k/f.txt", "f");
    let sources = [
        (f.path("z/m/k"), Conflict::KeepBoth),
        (f.path("new/z"), Conflict::Merge),
        (f.path("z/m"), Conflict::Merge),
    ];
    all_up(&f, &sources);
}
