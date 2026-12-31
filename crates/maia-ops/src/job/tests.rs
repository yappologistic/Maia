//! Jobs as the interface sees them: their turns, their questions, pausing and cancelling.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use maia_base::meant::Meant;
use maia_base::the_bin;

use super::*;
use crate::copy::tests::STUCK;
use crate::fixture::{Fixture, over, until};
use crate::transfer::Transfer;
use crate::trash::{Item, NoTrash};
use crate::undo::Stack;

fn copy(f: &Fixture, name: &str, into: &str) -> Job {
    let into = f.folder(into);
    let transfer = Transfer::new(vec![f.path(name)], into);
    f.engine.start(Task::Copy(transfer), false)
}

fn waits_for(job: &Job, label: &str) {
    let behind = Phase::Waiting(label.to_owned());
    until("its place in the line", || job.progress().phase == behind);
}

#[test]
fn jobs_on_one_disk_take_turns() {
    let f = Fixture::new("queue");
    f.write(STUCK, "x");
    f.write("small.txt", "small");
    f.write("moved.txt", "moved");
    let first = copy(&f, STUCK, "out1");
    until("the first to hold the disk", || {
        f.engine.running() == [first.id]
    });
    let second = copy(&f, "small.txt", "out2");
    let label = format!("Copying {STUCK}");
    waits_for(&second, &label);
    // A rename on the same disk goes ahead.
    let elsewhere = Transfer::new(vec![f.path("moved.txt")], f.folder("elsewhere"));
    assert!(f.run(Task::Move(elsewhere)).is_ok());
    // Told to start now, one does, though the first still has the disk.
    let third = copy(&f, "small.txt", "out3");
    waits_for(&third, &label);
    third.start_now();
    assert!(over(&third).is_ok());
    assert_eq!(f.read("out3/small.txt"), "small");
    // Cancelled while it waits: over, and nothing copied.
    let fourth = copy(&f, "small.txt", "out4");
    waits_for(&fourth, &label);
    fourth.cancel();
    assert!(over(&fourth).cancelled);
    assert!(!f.path("out4/small.txt").exists());
    if let Some(far) = &f.far {
        // Another disk is another line.
        fs::write(far.join("there.txt"), "there").unwrap();
        let there = Transfer::new(vec![far.join("there.txt")], far.join("out"));
        fs::create_dir(far.join("out")).unwrap();
        assert!(f.run(Task::Copy(there)).is_ok());
    }
    assert!(!second.is_finished() && !f.path("out2/small.txt").exists());
    first.cancel();
    assert!(over(&second).is_ok());
    assert_eq!(f.engine.running(), [0; 0]);
}

/// The lists wait for what came of it, and nothing could be taken back any more.
#[test]
fn an_undo_that_is_cancelled_while_it_waits_can_be_asked_for_again() {
    let f = Fixture::new("undo-waits");
    let Some(far) = f.other_disk() else {
        return;
    };
    f.write("a.txt", "a");
    f.write(STUCK, "x");
    let mut stack = Stack::default();
    let away = Transfer::new(vec![f.path("a.txt")], far);
    f.done(Task::Move(away), &mut stack);
    for again in [false, true] {
        let first = copy(&f, STUCK, "out");
        until("the first to hold the disk", || {
            f.engine.running() == [first.id]
        });
        // However often.
        for _ in 0..3 {
            let next = if again { stack.redo() } else { stack.undo() };
            let job = f.engine.start(Task::Undo(next.unwrap()), false);
            waits_for(&job, &format!("Copying {STUCK}"));
            job.cancel();
            let outcome = over(&job);
            assert!(outcome.cancelled);
            stack.record(outcome.record.expect("a record"));
            assert!(stack.has_rest(again), "several steps end here");
        }
        first.cancel();
        over(&first);
        let outcome = if again {
            f.redo(&mut stack)
        } else {
            f.undo(&mut stack)
        };
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.path("a.txt").exists(), !again);
        assert!(!stack.has_rest(again));
    }
}

#[test]
fn waiting_jobs_go_in_the_order_they_are_put() {
    let f = Fixture::new("order");
    f.write(STUCK, "x");
    let first = copy(&f, STUCK, "out");
    until("the first to hold the disk", || {
        f.engine.running() == [first.id]
    });
    let mut jobs = Vec::new();
    for name in ["a", "b", "c", "d"] {
        f.write(name, name);
        jobs.push(copy(&f, name, "out"));
        let count = jobs.len();
        until("it to stand in line", || f.engine.waiting().len() == count);
    }
    let ids: Vec<u64> = jobs.iter().map(|job| job.id).collect();
    let [a, b, c, last] = ids[..] else { panic!() };
    assert_eq!(f.engine.waiting(), [a, b, c, last]);
    f.engine.move_to(last, Some(a));
    assert_eq!(f.engine.waiting(), [last, a, b, c]);
    f.engine.move_to(a, None);
    assert_eq!(f.engine.waiting(), [last, b, c, a]);
    f.engine.move_to(c, Some(b));
    assert_eq!(f.engine.waiting(), [last, c, b, a]);
    // One that runs, and one that is not there, stay out of it.
    f.engine.move_to(first.id, Some(last));
    f.engine.move_to(99, Some(last));
    assert_eq!(f.engine.waiting(), [last, c, b, a]);
    let (text, _) = summary(jobs.iter().chain([&first])).unwrap();
    assert!(text.starts_with("5 jobs · "), "{text}");
    first.cancel();
    for job in &jobs {
        assert!(over(job).is_ok());
    }
    assert_eq!(summary(&jobs), None);
    // Each began to work when those before it were done.
    let changed = |name: &str| {
        f.place("out")
            .enter()
            .unwrap()
            .beside(name)
            .look()
            .unwrap()
            .changed
    };
    let order = ["d", "c", "b", "a"].map(changed);
    assert!(order.is_sorted(), "{order:?}");
}

#[test]
fn a_paused_job_stands_still_and_its_time_too() {
    let f = Fixture::new("pause");
    for n in 0..200 {
        f.write(&format!("src/{n}"), "x");
    }
    f.folder("out");
    let transfer = Transfer::new(vec![f.path("src")], f.path("out"));
    let state = State::new(Wake::none());
    state.pause(true);
    let engine = Engine { ..f.engine.clone() };
    let job = Job {
        id: 1,
        label: Label::new(Verb::Copy, "src"),
        task: Arc::new(Task::Copy(transfer)),
        state: Arc::new(state),
        outcome: Arc::default(),
        queue: Arc::default(),
    };
    let running = job.clone();
    start("test", move || engine.run(&running, false)).unwrap();
    until("it to stand still", || {
        job.progress().phase == Phase::Paused
    });
    let before = job.progress();
    std::thread::sleep(Duration::from_millis(80));
    let after = job.progress();
    assert_eq!((before.files.done, after.files.done), (0, 0));
    assert!(
        after.active.abs_diff(before.active) < Duration::from_millis(40),
        "{after:?}"
    );
    assert_eq!(after.pace(), "paused");
    assert!(job.is_paused());
    job.resume();
    assert!(over(&job).is_ok());
    assert_eq!(job.progress().files.done, 200);
    let ended = job.progress().active;
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(job.progress().active, ended);
}

fn asked(job: &Job, name: &str) -> Clash {
    let mut found = None;
    until("the question", || {
        if let Phase::Asking(clash) = job.progress().phase
            && clash.name() == name
        {
            found = Some(clash);
        }
        found.is_some()
    });
    found.unwrap()
}

#[test]
fn a_job_asks_about_taken_names_when_it_comes_to_them() {
    let f = Fixture::new("ask");
    for name in ["a", "b", "c", "d"] {
        f.write(&format!("src/{name}.txt"), &format!("new {name}"));
    }
    for name in ["a", "b", "c"] {
        f.write(&format!("out/{name}.txt"), &format!("old {name}"));
    }
    f.write("src/box/new.txt", "new");
    f.write("out/box/old.txt", "old");
    let two_days = SystemTime::now() - Duration::from_mins(2 * 24 * 60 + 1);
    let old = fs::File::options()
        .write(true)
        .open(f.path("out/a.txt"))
        .unwrap();
    old.set_modified(two_days).unwrap();
    let asking = |names: &[&str], task: fn(Transfer) -> Task| {
        let sources: Vec<PathBuf> = names.iter().map(|name| f.path("src").join(name)).collect();
        let mut transfer = Transfer::new(sources, f.path("out"));
        transfer.otherwise = Conflict::Ask;
        f.engine.start(task(transfer), false)
    };
    let answer = |conflict: Conflict, for_all: bool| Answer { conflict, for_all };

    let job = asking(&["a.txt", "b.txt", "c.txt", "d.txt"], Task::Copy);
    let clash = asked(&job, "a.txt");
    assert_eq!(
        (clash.note.as_str(), clash.folders, clash.others),
        ("older by 2 days", false, 2)
    );
    std::thread::sleep(Duration::from_millis(60));
    let progress = job.progress();
    assert!(progress.active < Duration::from_millis(50), "{progress:?}");
    job.answer(answer(Conflict::Replace, false));
    assert_eq!(asked(&job, "b.txt").others, 1);
    assert_eq!(f.read("out/a.txt"), "new a");
    assert_eq!(f.trash.list().len(), 1);
    job.answer(answer(Conflict::Skip, true));
    assert!(over(&job).is_ok());
    let texts = ["b", "c", "d"].map(|name| f.read(&format!("out/{name}.txt")));
    assert_eq!(texts, ["old b", "old c", "new d"]);

    let job = asking(&["box"], Task::Copy);
    assert!(asked(&job, "box").folders);
    job.answer(answer(Conflict::Merge, false));
    assert!(over(&job).is_ok());
    assert!(f.path("out/box/old.txt").exists() && f.path("out/box/new.txt").exists());

    let job = asking(&["b.txt"], Task::Move);
    asked(&job, "b.txt");
    job.answer(answer(Conflict::KeepBoth, false));
    assert!(over(&job).is_ok());
    assert!(!f.path("src/b.txt").exists());
    assert_eq!(f.read("out/b (1).txt"), "new b");

    f.write("src/z.txt", "z");
    let job = asking(&["c.txt", "z.txt"], Task::Copy);
    asked(&job, "c.txt");
    job.cancel();
    assert!(over(&job).cancelled);
    assert!(!f.path("out/z.txt").exists());
    assert_eq!(f.read("out/c.txt"), "old c");
}

#[test]
fn a_copy_that_somebody_works_on_while_others_follow_is_not_taken_away() {
    let f = Fixture::new("at-work-already");
    f.write("src/a.txt", "a");
    f.write("src/box/b.txt", "b");
    f.write("src/z.txt", "z");
    f.write("out/box/old.txt", "old");
    f.write("out/z.txt", "old");
    let sources = ["src/a.txt", "src/box", "src/z.txt"].map(|name| f.path(name));
    let mut copy = Transfer::new(sources.into(), f.path("out"));
    copy.otherwise = Conflict::Ask;
    copy.decided = [(f.path("src/box"), Conflict::Merge)].into();
    let job = f.engine.start(Task::Copy(copy), false);
    asked(&job, "z.txt");
    f.write("out/a.txt", "a day of work");
    f.write("out/box/b.txt", "another day");
    job.answer(Answer {
        conflict: Conflict::KeepBoth,
        for_all: false,
    });
    let mut stack = Stack::default();
    stack.record(over(&job).record.unwrap());

    let outcome = f.undo(&mut stack);
    assert_eq!(outcome.problems.len(), 2, "{:?}", outcome.problems);
    assert_eq!(f.read("out/a.txt"), "a day of work");
    assert_eq!(f.read("out/box/b.txt"), "another day");
    assert!(!f.path("out/z (1).txt").exists());
}

#[test]
fn an_answer_that_comes_late_answers_nothing() {
    let state = State::new(Wake::none());
    state.answer(Answer {
        conflict: Conflict::Replace,
        for_all: true,
    });
    let clash = Clash {
        from: "/a".into(),
        there: "/b".into(),
        note: String::new(),
        folders: false,
        others: 0,
        no_trash: NoTrash::default(),
    };
    std::thread::scope(|scope| {
        let asking = scope.spawn(|| state.ask(clash));
        until("the question", || {
            matches!(state.progress().phase, Phase::Asking(_))
        });
        state.answer(Answer {
            conflict: Conflict::Skip,
            for_all: false,
        });
        assert_eq!(asking.join().unwrap().unwrap().conflict, Conflict::Skip);
    });
}

#[test]
fn new_things_get_a_free_name_and_are_taken_back() {
    let f = Fixture::new("create");
    f.write("New folder/x", "x");
    f.write("target.txt", "t");
    let mut stack = Stack::default();
    let root = f.root().to_path_buf();
    let made = f.done(
        Task::NewFolder(root.clone(), "New folder".into()),
        &mut stack,
    );
    assert_eq!(made.made, [f.path("New folder (1)")]);
    assert_eq!(stack.next_undo().unwrap().label, "Create New folder");
    f.done(
        Task::NewFile(root.clone(), "New file.txt".into()),
        &mut stack,
    );
    assert_eq!(f.read("New file.txt"), "");
    let link = |plain, into: PathBuf| Task::Link {
        targets: vec![f.path("target.txt")],
        into,
        plain,
    };
    f.done(link(false, root.clone()), &mut stack);
    f.done(link(true, f.folder("links")), &mut stack);
    for name in ["target.txt (link)", "links/target.txt"] {
        assert_eq!(fs::read_link(f.path(name)).unwrap(), f.path("target.txt"));
    }
    for _ in 0..4 {
        assert!(f.undo(&mut stack).is_ok());
    }
    assert_eq!(
        f.tree(),
        ["New folder/", "New folder/x: x", "links/", "target.txt: t"]
    );
    for bad in ["", "a/b", ".."] {
        assert_eq!(
            f.run(Task::NewFolder(root.clone(), bad.into()))
                .problems
                .len(),
            1
        );
    }
    let nowhere = f.run(Task::NewFile(f.path("nowhere"), "a".into()));
    assert_eq!(nowhere.problems.len(), 1);
}

#[test]
fn what_is_restored_goes_back_to_the_trash_with_undo() {
    let f = Fixture::new("back");
    f.write("a", "old");
    f.run(Task::Trash(vec![f.path("a")]));
    let item = f.trash.list();
    f.write("a", "new");
    // Its place is taken: that is said, and nothing is lost.
    let refused = f.run(Task::Restore(item.clone()));
    assert_eq!(refused.problems.len(), 1);
    assert_eq!((f.read("a").as_str(), f.trash.list().len()), ("new", 1));

    let mut stack = Stack::default();
    let over = f.run(Task::RestoreOver(item));
    assert!(over.is_ok());
    assert_eq!((f.read("a").as_str(), f.trash.list().len()), ("old", 1));
    stack.record(over.record.unwrap());
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!((f.read("a").as_str(), f.trash.list().len()), ("new", 1));

    fs::remove_file(f.path("a")).unwrap();
    let plain = f.run(Task::Restore(f.trash.list()));
    stack.record(plain.record.unwrap());
    assert_eq!(f.read("a"), "old");
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!((f.tree().len(), f.trash.list().len()), (0, 1));
}

#[test]
fn a_folder_made_for_what_is_restored_is_not_in_the_way_of_the_real_one() {
    let f = Fixture::new("made-for-it");
    f.write("box/a", "a");
    f.write("box/b", "b");
    let before = f.tree();
    let mut stack = Stack::default();
    f.done(Task::Trash(vec![f.path("box/a")]), &mut stack);
    f.done(Task::Trash(vec![f.path("box")]), &mut stack);
    let is_a = |item: &Item| item.original.ends_with("a");
    let a = f.trash.list().into_iter().filter(is_a).collect();
    f.done(Task::Restore(a), &mut stack);
    for _ in 0..3 {
        assert_eq!(f.tree(), ["box/", "box/a: a"]);
        assert!(f.undo(&mut stack).is_ok());
        assert_eq!(f.tree(), [""; 0]);
        assert!(f.redo(&mut stack).is_ok());
    }
    for _ in 0..3 {
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
    assert_eq!(f.tree(), before);
}

#[test]
fn of_two_versions_the_one_that_could_not_go_back_is_still_in_the_trash() {
    let f = Fixture::new("versions");
    for text in ["first", "second"] {
        f.write("a", text);
        f.run(Task::Trash(vec![f.path("a")]));
    }
    let outcome = f.run(Task::Restore(f.trash.list()));
    assert_eq!(outcome.problems.len(), 1, "their place is one");
    let left = f.trash.list();
    assert_eq!((outcome.changed.gone.len(), left.len()), (1, 1));
    assert!(!outcome.changed.gone.contains(&left[0].file));
}

#[test]
fn trashed_deleted_and_restored() {
    let f = Fixture::new("away");
    for name in ["a", "b", "c"] {
        f.write(name, name);
    }
    let mut stack = Stack::default();
    let some = vec![f.path("a"), f.path("missing"), f.path("b")];
    let outcome = f.run(Task::Trash(some));
    assert_eq!(outcome.problems.len(), 1);
    assert_eq!(outcome.changed.gone, [f.path("a"), f.path("b")]);
    let Some(crate::undo::Record::New(change)) = &outcome.record else {
        panic!("{outcome:?}")
    };
    assert_eq!(change.label, concat!("Move 3 items to ", the_bin!()));
    assert_eq!(change.kind.count(), 2, "only what went");
    stack.record(outcome.record.unwrap());
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), ["a: a", "b: b", "c: c"]);

    f.run(Task::Trash(vec![f.path("a"), f.path("b")]));
    let items = f.trash.list();
    let (a, b): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(|item| item.original == f.path("a"));
    let restored = f.run(Task::Restore(a));
    assert!(restored.is_ok());
    assert_eq!(f.read("a"), "a");
    assert!(f.run(Task::Purge(seen(&b))).is_ok());
    assert_eq!(f.trash.list().len(), 0);
    let gone = f.run(Task::Delete(Meant::all([f.path("c")])));
    assert!(gone.is_ok() && gone.record.is_none());
    assert_eq!(f.tree(), ["a: a"]);
}

/// The things in the trash as they are when the person is asked about them.
fn seen(items: &[Item]) -> Vec<(Item, Meant)> {
    let seen = |item: &Item| (item.clone(), Meant::now(item.file.clone()));
    items.iter().map(seen).collect()
}

#[test]
fn what_took_the_place_of_what_was_asked_about_is_not_deleted() {
    let f = Fixture::new("another");
    for name in ["a", "b", "thrown"] {
        f.write(name, name);
    }
    let asked = Task::Delete(Meant::all([f.path("a"), f.path("b")]));
    f.trash.put(&f.path("thrown")).unwrap();
    let items = f.trash.list();
    let purge = Task::Purge(seen(&items));
    for path in [&f.path("a"), &items[0].file] {
        fs::rename(f.write("new", "another"), path).unwrap();
    }
    for task in [asked, purge] {
        let outcome = f.run(task);
        assert_eq!(outcome.problems.len(), 1, "{:?}", outcome.problems);
        let said = outcome.problems[0].to_string();
        assert!(said.contains("something else has this name now"), "{said}");
    }
    assert_eq!(f.tree(), ["a: another"]);
    assert_eq!(fs::read_to_string(&items[0].file).unwrap(), "another");
}

/// As in a tree in which a folder is open and all rows down to one in it are chosen.
#[test]
fn what_is_in_a_folder_that_goes_too_goes_with_it() {
    let f = Fixture::new("with-it");
    let paths = ["box", "box/a.txt", "box/in", "box/in/b.txt"].map(|name| f.path(name));
    let moved = |into: &Path| Task::Move(Transfer::new(paths.to_vec(), into));
    let gone = |task: &dyn Fn() -> Task| {
        f.write("box/a.txt", "a");
        f.write("box/in/b.txt", "b");
        let outcome = f.run(task());
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert!(!f.path("box").exists());
    };
    let arrived = |into: &Path| {
        assert_eq!(fs::read(into.join("box/in/b.txt")).unwrap(), b"b");
        // And not a second time beside it.
        assert_eq!(fs::read_dir(into).unwrap().count(), 1);
    };
    gone(&|| Task::Trash(paths.to_vec()));
    gone(&|| Task::Delete(Meant::all(paths.clone())));
    let into = f.folder("to");
    gone(&|| moved(&into));
    arrived(&into);
    if let Some(far) = f.other_disk() {
        let into = far.join("to");
        fs::create_dir(&into).unwrap();
        gone(&|| moved(&into));
        arrived(&into);
    }
}

#[test]
fn what_is_in_a_folder_that_stays_goes_by_itself() {
    let f = Fixture::new("without-it");
    f.write("box/a.txt", "a");
    let paths = [f.path("box"), f.path("box/a.txt")];
    let mut transfer = Transfer::new(paths.to_vec(), f.folder("to"));
    f.folder("to/box");
    transfer.decided.insert(f.path("box"), Conflict::Skip);
    assert!(f.run(Task::Move(transfer)).is_ok());
    assert_eq!(f.tree(), ["box/", "to/", "to/a.txt: a", "to/box/"]);
}

/// Only the link goes, and not the folder it leads to.
#[test]
fn what_is_behind_a_link_that_goes_does_not_count_as_gone() {
    let f = Fixture::new("behind");
    f.write("box/a.txt", "a");
    if !maia_testkit::link(f.path("box"), &f.path("link")) {
        return;
    }
    let paths = vec![f.path("link"), f.path("link/a.txt")];
    let outcome = f.run(Task::Trash(paths));
    assert_eq!(outcome.problems.len(), 1);
    assert_eq!(f.tree(), ["box/", "box/a.txt: a"]);
}

#[test]
fn undo_of_a_name_leaves_another_folder_that_took_it_alone() {
    let f = Fixture::new("rename-taken");
    f.write("box/a.txt", "a");
    let plan = vec![
        (f.path("box"), "bag".into()),
        (f.path("box/a.txt"), "b.txt".into()),
    ];
    let mut stack = Stack::default();
    f.done(Task::Rename(plan), &mut stack);
    f.write("box/b.txt", "somebody else's");
    let outcome = f.undo(&mut stack);
    assert_eq!(outcome.problems.len(), 2, "{:?}", outcome.problems);
    let as_it_was = ["bag/", "bag/b.txt: a", "box/", "box/b.txt: somebody else's"];
    assert_eq!(f.tree(), as_it_was);
}

#[test]
fn undo_of_swapped_names_leaves_another_folder_alone_too() {
    let f = Fixture::new("rename-taken-swap");
    f.write("box/a", "1");
    f.write("box/b", "2");
    let plan = vec![
        (f.path("box/a"), "b".into()),
        (f.path("box/b"), "a".into()),
        (f.path("box"), "bag".into()),
    ];
    let before = f.tree();
    let mut stack = Stack::default();
    f.done(Task::Rename(plan), &mut stack);
    // One of the two is not there, so that nothing is in the way of the other.
    f.write("box/a", "somebody else's");
    let outcome = f.undo(&mut stack);
    assert_eq!(outcome.problems.len(), 3, "{:?}", outcome.problems);
    let as_it_was = [
        "bag/",
        "bag/a: 2",
        "bag/b: 1",
        "box/",
        "box/a: somebody else's",
    ];
    assert_eq!(f.tree(), as_it_was);
    // It can still be taken back once that folder is gone.
    fs::remove_dir_all(f.path("box")).unwrap();
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    assert_eq!(f.tree(), before);
}

#[test]
fn what_was_renamed_is_told_by_the_path_it_has_in_the_end() {
    let f = Fixture::new("rename-made");
    f.write("box/in/a.txt", "a");
    f.write("c.txt", "c");
    let plan = vec![
        (f.path("box/in/a.txt"), "b.txt".into()),
        (f.path("box"), "bag".into()),
        (f.path("c.txt"), "d.txt".into()),
        (f.path("box/in"), "out".into()),
    ];
    let outcome = f.run(Task::Rename(plan));
    let made = ["bag", "d.txt", "bag/out", "bag/out/b.txt"];
    assert_eq!(outcome.made, made.map(|name| f.path(name)));
}

#[test]
fn a_folder_and_what_is_in_it_are_renamed_at_once() {
    let f = Fixture::new("rename-both");
    f.write("box/a.txt", "a");
    let before = f.tree();
    let plan = vec![
        (f.path("box"), "bag".into()),
        (f.path("box/a.txt"), "b.txt".into()),
    ];
    let mut stack = Stack::default();
    f.done(Task::Rename(plan), &mut stack);
    for _ in 0..2 {
        assert_eq!(f.tree(), ["bag/", "bag/b.txt: a"]);
        let outcome = f.undo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.tree(), before);
        let outcome = f.redo(&mut stack);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
    }
}

/// As somebody does who wants another's files to go: the folder makes way for a link while the job
/// is under way.
#[test]
fn what_is_behind_a_folder_that_became_a_link_does_not_go_to_the_trash() {
    let f = Fixture::new("became-a-link");
    let first = f.write("here/first.txt", "first");
    let meant = f.write("box/a.txt", "meant");
    let stays = f.write("other/a.txt", "of somebody else");
    let state = State::new(Wake::none());
    state.pause(true);
    let engine = f.engine.clone();
    let job = Job {
        id: 1,
        label: Label::new(Verb::Move, "it"),
        task: Arc::new(Task::Trash(vec![first.clone(), meant])),
        state: Arc::new(state),
        outcome: Arc::default(),
        queue: Arc::default(),
    };
    let running = job.clone();
    start("test", move || engine.run(&running, false)).unwrap();
    until("it to stand still", || {
        job.progress().phase == Phase::Paused
    });
    fs::rename(f.path("box"), f.path("away")).unwrap();
    let (other, at) = (f.path("other"), f.path("box"));
    assert!(maia_testkit::link(&other, &at) || maia_testkit::junction(&other, &at));
    job.resume();
    let outcome = over(&job);
    assert!(stays.exists() && !first.exists());
    let said = outcome.problems.iter().map(ToString::to_string);
    let said = said.collect::<String>();
    assert!(said.contains("leads elsewhere now"), "{said}");
}
