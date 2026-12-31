//! Copying, moving, sorting and syncing through the engine, on real files.

use std::ffi::OsString;
use std::fs;
use std::time::{Duration, SystemTime};

use maia_base::Wake;
use maia_base::tool::{Tool, Tools};
use maia_base::work::Cancel;
use maia_testkit::{NO_TEXT, has, link, no_text, pipe};

use super::*;
use crate::copy::tests::{
    COPIED, PULLED_OUT, SPOILED, STUCK, UNFLUSHED, UNFLUSHED_LATER, UNFLUSHED_ONCE, UNREADABLE,
    VANISHING,
};
#[cfg(unix)]
use crate::copy::tests::{ELSEWHERE, FOLLOWING};
use crate::fixture::{
    BROKEN_OFF, Disk, Fixture, NO_HOLE, REFUSED, TELLS_CASE, read, tree, until, write,
};
use crate::job::{Answer, Engine, Note, Outcome, Phase, Task};
use crate::place::tests::was_settled;
use crate::sys::trash::tests::on_disk;
use crate::trash::Trash;
use crate::trash::tests::FULL;
use crate::undo::{Change, Kind, Record, Undoing};

fn copying(f: &Fixture, names: &[&str], into: &str) -> Transfer {
    let sources = names.iter().map(|name| f.path(name)).collect();
    Transfer::new(sources, f.path(into))
}

fn all(mut transfer: Transfer, conflict: Conflict) -> Transfer {
    transfer.otherwise = conflict;
    transfer
}

fn kind(outcome: &Outcome) -> Kind {
    match &outcome.record {
        Some(Record::New(change)) => change.kind.clone(),
        other => panic!("{other:?}"),
    }
}

fn texts(outcome: &Outcome) -> String {
    let texts: Vec<String> = outcome.problems.iter().map(ToString::to_string).collect();
    texts.join("\n")
}

/// A folder on the network can be there twice, with other numbers for all that is in it. Here a
/// link leads to it another way.
#[test]
fn a_file_does_not_take_its_own_place() {
    let f = Fixture::new("twice");
    let to = f.write("folder/a.txt", "the only one");
    if !link(f.path("folder"), &f.path("again")) {
        return;
    }
    let copies = vec![(f.path("again/a.txt"), to)];
    let done = f.run(Task::Sync {
        copies,
        remove: Vec::new(),
    });
    assert!(texts(&done).contains("in that folder already"), "{done:?}");
    assert_eq!(f.read("folder/a.txt"), "the only one");
    assert_eq!(fs::read_dir(f.path("folder")).unwrap().count(), 1);
    assert_eq!(f.trash.list(), []);
    // One that lies beside it is another.
    let version = f.write("folder/earlier.txt", "earlier");
    let to = f.path("folder/a.txt");
    assert!(f.run(Task::PutBack { version, to }).is_ok());
    assert_eq!(f.read("folder/a.txt"), "earlier");
}

#[test]
fn copies_keep_both_replace_merge_or_skip() {
    let f = Fixture::new("conflicts");
    f.write("src/a.txt", "new a");
    f.write("src/sub/b.txt", "b");
    f.write("dst/a.txt", "old a");
    f.write("dst/sub/keep.txt", "keep");
    let a = copying(&f, &["src/a.txt"], "dst");
    let both = f.run(Task::Copy(a.clone()));
    assert_eq!(kind(&both), Kind::Created(vec![f.path("dst/a (1).txt")]));
    assert_eq!(both.made, [f.path("dst/a (1).txt")]);
    assert_eq!(
        (f.read("dst/a (1).txt"), f.read("dst/a.txt")),
        ("new a".into(), "old a".into())
    );

    let mut both = copying(&f, &["src/a.txt", "src/sub"], "dst");
    both.decided = [
        (f.path("src/a.txt"), Conflict::Replace),
        (f.path("src/sub"), Conflict::Merge),
    ]
    .into();
    let replaced = f.run(Task::Copy(both));
    assert!(replaced.is_ok(), "{}", texts(&replaced));
    let made = vec![f.path("dst/a.txt"), f.path("dst/sub/b.txt")];
    let over = vec![f.path("dst/a.txt")];
    assert_eq!(kind(&replaced), Kind::Copied(made, over), "just what came");
    assert_eq!(f.read("dst/a.txt"), "new a");
    assert_eq!(tree(&f.path("dst/sub")), ["b.txt: b", "keep.txt: keep"]);
    let trashed = f.trash.list();
    assert_eq!(trashed.len(), 1);
    assert_eq!(trashed[0].original, f.path("dst/a.txt"));
    assert_eq!(read(&trashed[0].file), "old a");

    f.write("src/a.txt", "newer a");
    let skipped = f.run(Task::Copy(all(a, Conflict::Skip)));
    assert!(skipped.is_ok() && skipped.record.is_none() && skipped.changed.is_empty());
    assert_eq!(f.read("dst/a.txt"), "new a");
}

#[test]
fn replacing_only_what_is_older_and_landing_under_another_name() {
    let f = Fixture::new("newer");
    for (name, text) in [
        ("new.txt", "newer"),
        ("old.txt", "older"),
        ("named.txt", "mine"),
    ] {
        f.write(&format!("src/{name}"), text);
        f.write(&format!("dst/{name}"), "there");
    }
    let past = SystemTime::now() - Duration::from_secs(3600);
    for path in ["dst/new.txt", "src/old.txt"] {
        let file = fs::File::options().write(true).open(f.path(path)).unwrap();
        file.set_modified(past).unwrap();
    }
    let names = ["src/new.txt", "src/old.txt", "src/named.txt"];
    let mut transfer = all(copying(&f, &names, "dst"), Conflict::ReplaceOlder);
    let name = Conflict::Rename("kept.txt".into());
    transfer.decided.insert(f.path("src/named.txt"), name);
    let outcome = f.run(Task::Copy(transfer.clone()));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(f.read("dst/new.txt"), "newer");
    assert_eq!(f.read("dst/old.txt"), "there");
    assert_eq!(
        (f.read("dst/kept.txt"), f.read("dst/named.txt")),
        ("mine".into(), "there".into())
    );
    // A name typed there leads nowhere else.
    for bad in ["../out.txt", "", "..", "a/b"] {
        let name = Conflict::Rename(bad.into());
        transfer.decided = [(f.path("src/named.txt"), name)].into();
        transfer.sources = vec![f.path("src/named.txt")];
        assert_eq!(
            f.run(Task::Copy(transfer.clone())).problems.len(),
            1,
            "{bad}"
        );
    }
    assert!(!f.path("out.txt").exists());
}

#[test]
fn a_folder_does_not_go_into_itself() {
    let f = Fixture::new("itself");
    f.write("src/inner/x.txt", "x");
    let mut inside = vec!["src", "src/inner"];
    if link(f.path("src"), &f.path("alias")) {
        inside.push("alias/inner");
    }
    let before = f.tree();
    for into in inside {
        for task in [Task::Copy, Task::Move] {
            let outcome = f.run(task(copying(&f, &["src"], into)));
            assert_eq!(outcome.problems.len(), 1, "{into}");
            assert!(
                texts(&outcome).contains("into itself"),
                "{}",
                texts(&outcome)
            );
        }
    }
    assert_eq!(f.tree(), before);
    // Into the folder it is in: a second one, but nothing to move.
    f.run(Task::Copy(copying(&f, &["src"], ".")));
    assert!(f.path("src (1)/inner/x.txt").exists());
    let moved = f.run(Task::Move(copying(&f, &["src"], "")));
    assert!(moved.is_ok() && moved.record.is_none());
    assert!(f.path("src").exists());
}

#[test]
fn names_keep_their_bytes() {
    let f = Fixture::new("bytes");
    let name = no_text("caf", ".txt");
    if !has(NO_TEXT, f.takes(&name)) {
        return;
    }
    let source = f.folder("src").join(&name);
    let into = f.folder("dst");
    fs::write(&source, "latin-1").unwrap();
    let names = |folder: &Path| {
        let entries = fs::read_dir(folder).unwrap();
        let mut names: Vec<OsString> = entries.map(|e| e.unwrap().file_name()).collect();
        names.sort();
        names
    };
    let once = Transfer::new(vec![source.clone()], &into);
    for _ in 0..2 {
        assert!(f.run(Task::Copy(once.clone())).is_ok());
    }
    let two = [no_text("caf", " (1).txt"), name];
    assert_eq!(names(&into), two);
    assert!(f.run(Task::Move(all(once, Conflict::Replace))).is_ok());
    assert_eq!(names(&into), two);
    assert!(!source.exists());
    // As long as a name can be.
    let long = no_text(&"x".repeat(254), "");
    let source = f.path("src").join(&long);
    fs::write(&source, "new").unwrap();
    fs::write(into.join(&long), "old").unwrap();
    let transfer = Transfer::new(vec![source], &into);
    let outcome = f.run(Task::Copy(all(transfer, Conflict::Replace)));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(read(&into.join(&long)), "new");
}

#[test]
fn what_lies_deep_goes_everywhere() {
    let f = Fixture::new("deep");
    let deep = format!("src/{}/{}", "a".repeat(140), "b".repeat(140));
    f.write(&format!("{deep}/x.txt"), "x");
    f.folder("dst");
    let before = f.tree();
    let mut stack = crate::undo::Stack::default();
    f.done(Task::Copy(copying(&f, &["src"], "dst")), &mut stack);
    assert_eq!(f.read(&format!("dst/{deep}/x.txt")), "x");
    f.done(
        Task::Rename(vec![(f.path(&deep).join("x.txt"), "y.txt".into())]),
        &mut stack,
    );
    f.done(Task::Trash(vec![f.path(&deep).join("y.txt")]), &mut stack);
    f.done(Task::Move(copying(&f, &[&deep], "dst")), &mut stack);
    assert!(!f.path(&deep).exists());
    for _ in 0..4 {
        assert!(f.undo(&mut stack).is_ok());
    }
    assert_eq!(f.tree(), before);
}

#[test]
fn what_cannot_be_copied_costs_nothing_that_was_there() {
    let f = Fixture::new("safety");
    let bad = format!("{UNREADABLE}.txt");
    f.write(&format!("src/{bad}"), "x");
    f.write(&format!("src/box/{bad}"), "x");
    f.write("src/box/fine.txt", "fine");
    f.write(&format!("dst/{bad}"), "precious");
    f.write(&format!("dst/box/{bad}"), "precious too");
    let before = tree(&f.path("dst"));
    for (name, conflict) in [
        (format!("src/{bad}"), Conflict::Replace),
        ("src/box".to_owned(), Conflict::Merge),
        ("src/box".to_owned(), Conflict::KeepBoth),
        ("src/box".to_owned(), Conflict::Replace),
    ] {
        let transfer = all(copying(&f, &[&name], "dst"), conflict);
        let outcome = f.run(Task::Copy(transfer));
        assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
        assert_eq!(outcome.refused(crate::job::Reason::Denied), [f.path(&name)]);
        assert!(outcome.record.is_none());
        assert_eq!(tree(&f.path("dst")), before);
    }
    assert_eq!(f.trash.list().len(), 0);
    // A source that is gone, among others that are there.
    f.write("src/ok.txt", "ok");
    let some = copying(&f, &["src/gone.txt", "src/ok.txt"], "dst");
    let outcome = f.run(Task::Copy(some));
    assert_eq!((outcome.problems.len(), outcome.made.len()), (1, 1));
    // And a folder to copy into that is not there.
    let outcome = f.run(Task::Copy(copying(&f, &["src/ok.txt"], "nowhere")));
    assert_eq!(outcome.problems.len(), 1);
    assert!(!f.path("nowhere").exists());
}

#[test]
fn a_merge_replaces_only_after_everything_is_copied() {
    let f = Fixture::new("merge");
    f.write("src/a/1.txt", "new");
    f.write("src/thing/inside.txt", "a folder now");
    f.write("src/plain", "a file now");
    f.write("dst/a/1.txt", "old");
    f.write("dst/thing", "was a file");
    f.write("dst/plain/deep.txt", "was a folder");
    f.write("dst/own.txt", "own");
    let into = f.path("dst");
    let source = f.path("src");
    fs::rename(&source, f.folder("from").join("dst")).unwrap();
    let transfer = all(copying(&f, &["from/dst"], ""), Conflict::Merge);
    let expected = [
        "a/",
        "a/1.txt: new",
        "own.txt: own",
        "plain: a file now",
        "thing/",
        "thing/inside.txt: a folder now",
    ];
    let mut stack = crate::undo::Stack::default();
    let before = f.tree();
    let outcome = f.done(Task::Copy(transfer.clone()), &mut stack);
    assert_eq!(tree(&into), expected);
    let Kind::Copied(_, replaced) = kind(&outcome) else {
        panic!("{outcome:?}")
    };
    assert_eq!(replaced.len(), 3);
    let mut trashed: Vec<_> = f
        .trash
        .list()
        .into_iter()
        .map(|item| item.original)
        .collect();
    trashed.sort();
    assert_eq!(
        trashed,
        ["a/1.txt", "plain", "thing"].map(|name| into.join(name))
    );
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
    // Moved, the same, by renames alone.
    let outcome = f.done(Task::Move(transfer), &mut stack);
    assert_eq!(tree(&into), expected);
    assert!(!f.path("from/dst").exists());
    let Kind::Merged(_, replaced, emptied) = kind(&outcome) else {
        panic!("{outcome:?}")
    };
    assert_eq!(replaced.len(), 3);
    let emptied: Vec<_> = emptied.iter().map(|(path, _)| path).collect();
    assert!(emptied.contains(&&f.path("from/dst")), "{emptied:?}");
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
}

#[test]
fn copies_are_read_back_when_asked() {
    let f = Fixture::new("check");
    let big: Vec<u8> = (0..3_000_000_u32).map(|i| (i * 7 % 253) as u8).collect();
    fs::write(f.path("big.bin"), &big).unwrap();
    f.write("box/a.txt", "a");
    f.write("box/deep/b.txt", "b");
    let bad = format!("{SPOILED} photo.jpg");
    f.write(&format!("bad/{bad}"), "photo");
    f.write("bad/keep.txt", "keep");
    // Where a disk has the bytes twice for the asking there is nothing to be read back.
    let far = f.far.clone().unwrap_or_else(|| f.folder("far"));
    let out = far.join("out");
    let there = far.join("there");
    fs::create_dir_all(there.join("bad")).unwrap();
    fs::create_dir(&out).unwrap();
    let into = |to: &Path, names: &[&str]| {
        let sources = names.iter().map(|name| f.path(name)).collect();
        Transfer::new(sources, to)
    };
    let into_out = |names: &[&str]| Task::Copy(into(&out, names));
    let checked = |task: Task| {
        let job = f.engine.start(task, true);
        (job.wait(), job.progress())
    };
    let (outcome, progress) = checked(into_out(&["big.bin", "box"]));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    let twice = 2 * (big.len() as u64 + 2);
    assert_eq!((progress.bytes.done, progress.bytes.total), (twice, twice));
    assert!(fs::read(out.join("big.bin")).unwrap() == big);

    let text = "read back from the disk differently";
    let (outcome, _) = checked(into_out(&["bad"]));
    assert!(
        outcome.problems.len() == 1 && texts(&outcome).contains(text),
        "{}",
        texts(&outcome)
    );
    assert!(!out.join("bad").exists());
    // Not asked for, nobody sees it.
    assert!(f.run(into_out(&["bad"])).is_ok());
    assert_ne!(f.read("bad/keep.txt"), "");

    // Merged over a good one: that one stays where it is, and in no trash.
    fs::write(there.join("bad").join(&bad), "the old photo").unwrap();
    let merge = all(into(&there, &["bad"]), Conflict::Merge);
    let (outcome, _) = checked(Task::Copy(merge));
    assert!(texts(&outcome).contains(text));
    assert_eq!(tree(&there.join("bad")), [format!("{bad}: the old photo")]);
    assert_eq!(f.trash.list().len(), 0);

    if f.other_disk().is_none() {
        return;
    }
    let away = |name: &str| Task::Move(into(&far, &[name]));
    let (outcome, _) = checked(away("bad"));
    assert_eq!(outcome.problems.len(), 1);
    assert!(f.path("bad").join(&bad).exists() && !far.join("bad").exists());
    let (outcome, _) = checked(away("box"));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert!(!f.path("box").exists());
    assert_eq!(read(&far.join("box/deep/b.txt")), "b");
}

/// A computer that goes off must not leave the copy under its hidden name and no original. Whoever
/// has the original still does not wait for the disk with each file, which would take most of the
/// time.
#[test]
fn only_what_loses_its_original_waits_for_the_disk_to_have_its_name() {
    let f = Fixture::new("settled");
    f.write("a.txt", "a");
    f.write("box/sub/b.txt", "new");
    let _ = (f.folder("to"), f.folder("there"));
    assert!(f.run(Task::Copy(copying(&f, &["a.txt"], "to"))).is_ok());
    assert!(!was_settled(&f.path("to/a.txt")));
    assert!(f.run(Task::Move(copying(&f, &["a.txt"], "there"))).is_ok());
    assert!(!was_settled(&f.path("there/a.txt")));
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    fs::create_dir_all(far.join("box/sub")).unwrap();
    fs::write(far.join("box/sub/b.txt"), "old").unwrap();
    let away = Transfer::new(vec![f.path("there/a.txt"), f.path("box")], &far);
    let outcome = f.run(Task::Move(all(away, Conflict::Merge)));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(read(&far.join("box/sub/b.txt")), "new");
    assert!(was_settled(&far.join("a.txt")));
    // Elsewhere the two swap their names.
    if cfg!(windows) {
        assert!(was_settled(&far.join("box/sub/b.txt")));
    }
}

#[test]
fn a_move_to_another_disk_keeps_what_it_could_not_copy_whole() {
    let f = Fixture::new("far");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    f.write("trip/raw/1.raw", "raw");
    f.write("trip/notes.txt", "n");
    let odd = f.path("trip/raw/pipe");
    if !pipe(&odd) {
        return;
    }
    let go = || f.run(Task::Move(Transfer::new(vec![f.path("trip")], &far)));
    let outcome = go();
    assert!(
        texts(&outcome).contains("trip/raw/pipe"),
        "{}",
        texts(&outcome)
    );
    assert_eq!(f.read("trip/raw/1.raw"), "raw");
    assert!(
        outcome.record.is_none(),
        "a move that Undo cannot take back"
    );
    fs::remove_file(odd).unwrap();
    fs::remove_dir_all(far.join("trip")).unwrap();
    let outcome = go();
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert!(!f.path("trip").exists());
    assert_eq!(read(&far.join("trip/raw/1.raw")), "raw");
    assert_eq!(outcome.changed.gone, [f.path("trip")]);
    assert_eq!(outcome.changed.arrived, [far]);
}

#[test]
fn the_original_stays_when_the_copy_may_not_be_on_the_other_disk() {
    let f = Fixture::new("unflushed");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    let into = far.join(UNFLUSHED);
    fs::create_dir(&into).unwrap();
    f.write("trip/raw/1.raw", "raw");
    f.write("one.txt", "one");
    let sources = vec![f.path("trip"), f.path("one.txt")];
    let outcome = f.run(Task::Move(Transfer::new(sources, &into)));
    let said = texts(&outcome);
    assert_eq!(outcome.problems.len(), 2, "{said}");
    assert!(said.contains("so the original was kept"), "{said}");
    assert_eq!(f.read("trip/raw/1.raw"), "raw");
    assert_eq!(f.read("one.txt"), "one");
    // The copies are left too, and lists are told of them; there is nothing to undo.
    assert_eq!(read(&into.join("one.txt")), "one");
    assert_eq!(outcome.changed.arrived, std::slice::from_ref(&into));
    assert!(outcome.changed.gone.is_empty() && outcome.record.is_none());
    assert_eq!(f.trash.list().len(), 0);
    // Nor does one go early because the folder it is in goes after it.
    let sources = vec![f.path("trip/raw/1.raw"), f.path("trip")];
    let outcome = f.run(Task::Move(Transfer::new(sources, &into)));
    assert_eq!(outcome.problems.len(), 2, "{}", texts(&outcome));
    assert_eq!(f.read("trip/raw/1.raw"), "raw");
    assert!(outcome.changed.gone.is_empty() && outcome.record.is_none());
}

#[test]
fn a_write_that_failed_keeps_all_originals_though_the_disk_says_it_only_once() {
    let f = Fixture::new("unflushed-once");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    let into = far.join(UNFLUSHED_ONCE);
    fs::create_dir(&into).unwrap();
    f.write("one.txt", "one");
    f.write("box/a.txt", "a");
    f.write("box/b.txt", "b");
    // The second is finished before the folder it is in goes, and is told of what failed. That
    // may well have been the first.
    let sources = vec![f.path("one.txt"), f.path("box/a.txt"), f.path("box")];
    let outcome = f.run(Task::Move(Transfer::new(sources, &into)));
    assert_eq!(outcome.problems.len(), 3, "{}", texts(&outcome));
    assert_eq!(f.read("one.txt"), "one");
    assert_eq!(f.read("box/a.txt"), "a");
    assert_eq!(f.read("box/b.txt"), "b");
    assert!(outcome.changed.gone.is_empty() && outcome.record.is_none());
}

/// The same where copies are read back, for which the disk is waited for after each of them.
#[test]
fn a_write_that_failed_before_a_copy_was_read_back_keeps_all_originals_too() {
    let f = Fixture::new("unflushed-check");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    let into = far.join(UNFLUSHED_ONCE);
    fs::create_dir(&into).unwrap();
    for name in ["one.txt", "two.txt"] {
        f.write(name, name);
    }
    let sources = vec![f.path("one.txt"), f.path("two.txt")];
    let task = Task::Move(Transfer::new(sources, &into));
    let outcome = f.engine.start(task, true).wait();
    assert_eq!(outcome.problems.len(), 2, "{}", texts(&outcome));
    for name in ["one.txt", "two.txt"] {
        assert_eq!(f.read(name), name);
    }
}

#[test]
fn a_copy_is_not_read_back_before_its_disk_has_it() {
    let f = Fixture::new("unflushed-copy");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    let into = far.join(UNFLUSHED);
    fs::create_dir(&into).unwrap();
    let task = Task::Copy(Transfer::new(vec![f.write("one.txt", "one")], &into));
    let outcome = f.engine.start(task, true).wait();
    assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
    assert!(tree(&into).is_empty(), "{:?}", tree(&into));
}

#[test]
fn a_disk_is_waited_for_again_for_what_is_copied_after_that() {
    let f = Fixture::new("unflushed-later");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    let into = far.join(UNFLUSHED_LATER);
    fs::create_dir(&into).unwrap();
    f.write("box/a.txt", "a");
    f.write("box/b.txt", "b");
    // The first is finished before the folder it is in is copied.
    let sources = vec![f.path("box/a.txt"), f.path("box")];
    let outcome = f.run(Task::Move(Transfer::new(sources, &into)));
    assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
    assert_eq!(f.tree(), ["box/", "box/b.txt: b"]);
    assert_eq!(read(&into.join("a.txt")), "a");
}

/// A folder that is there already can be another disk than the one it is in.
#[test]
fn the_disk_that_a_merge_wrote_to_is_the_one_that_is_waited_for() {
    let f = Fixture::new("merged-mount");
    let outer = f.folder("into");
    let Some(_outer) = Disk::small(&outer, 1024) else {
        return;
    };
    let inner = outer.join("box/disk");
    fs::create_dir_all(&inner).unwrap();
    let Some(_inner) = Disk::small(&inner, 1024) else {
        return;
    };
    let number = |at: &Path| Place::new(&at.join("x")).unwrap().folder().id().unwrap();
    let [outer_number, inner_number] = [&outer, &inner].map(|at| number(at).disk);
    let run = |check| {
        f.write("box/disk/a.txt", "a");
        let task = Task::Move(all(copying(&f, &["box"], "into"), Conflict::Merge));
        f.engine.start(task, check).wait()
    };
    for check in [false, true] {
        lock(&PULLED_OUT).push(inner_number);
        let outcome = run(check);
        lock(&PULLED_OUT).retain(|disk| *disk != inner_number);
        assert_eq!(f.read("box/disk/a.txt"), "a", "{}", texts(&outcome));
        assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
        let _ = fs::remove_file(inner.join("a.txt"));
        let outcome = run(check);
        assert!(outcome.is_ok(), "{}", texts(&outcome));
        assert!(!f.path("box").exists());
        assert_eq!(read(&inner.join("a.txt")), "a");
        fs::remove_file(inner.join("a.txt")).unwrap();
    }
    // Into the mounted folder itself, the disk it is in has nothing to do with it.
    f.write("disk/a.txt", "a");
    lock(&PULLED_OUT).push(outer_number);
    let task = all(copying(&f, &["disk"], "into/box"), Conflict::Merge);
    let outcome = f.run(Task::Move(task));
    lock(&PULLED_OUT).retain(|disk| *disk != outer_number);
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert!(!f.path("disk").exists());
}

/// A program that is a disk, or one on the network, says of each file by itself that it has it.
#[test]
fn a_disk_that_answers_by_file_is_asked_so_wherever_it_is() {
    let Some((f, disk)) = Fixture::caseless("merged-by-file") else {
        return;
    };
    let was_asked = |from: &Path| {
        let copied = lock(&COPIED);
        copied.iter().rfind(|(path, _)| path == from).unwrap().1
    };
    // Mounted at a folder that is merged into.
    for task in [Task::Copy, Task::Move] {
        let from = ["disk/a.txt", "disk/new/b.txt"].map(|name| f.write(name, "x"));
        let into = Transfer::new(vec![f.path("disk")], disk.parent().unwrap());
        let outcome = f.run(task(all(into, Conflict::Merge)));
        assert!(outcome.is_ok(), "{}", texts(&outcome));
        assert_eq!(from.map(|from| was_asked(&from)), [true, true]);
        fs::remove_file(disk.join("a.txt")).unwrap();
        fs::remove_dir_all(disk.join("new")).unwrap();
    }
    // Nor is what the first thing goes to all there is. A move is taken back from its end.
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    let two = disk.join("two.txt");
    fs::write(&two, "two").unwrap();
    let sources = vec![two.clone(), f.write("one.txt", "one")];
    let mut stack = crate::undo::Stack::default();
    f.done(Task::Move(Transfer::new(sources, &far)), &mut stack);
    let outcome = f.undo(&mut stack);
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!([f.read("one.txt"), read(&two)], ["one", "two"]);
    assert!(!was_asked(&far.join("one.txt")));
    assert!(was_asked(&far.join("two.txt")));
}

type Way = fn(Transfer) -> Task;

/// A folder, on another disk if there is one, and the ways to get there that make copies.
fn where_copies_are_made(f: &Fixture) -> (PathBuf, &'static [Way]) {
    match &f.far {
        Some(far) => (far.clone(), &[Task::Copy, Task::Move]),
        None => (f.folder("dst"), &[Task::Copy]),
    }
}

#[test]
fn cancelled_in_the_middle_nothing_half_done_is_left() {
    let f = Fixture::new("cancel");
    f.write("src/1.txt", "one");
    f.write(&format!("src/2 folder/{STUCK}"), "never ends");
    f.write("src/2 folder/a.txt", "a");
    f.write("src/3.txt", "three");
    let (into, tasks) = where_copies_are_made(&f);
    let names = ["src/1.txt", "src/2 folder", "src/3.txt"];
    for &task in tasks {
        write(&into.join("1.txt"), "was there");
        let mut transfer = copying(&f, &names, "x");
        transfer.into.clone_from(&into);
        let job = f.engine.start(task(transfer), false);
        // The first is done and the second under way.
        until("the first", || into.join("1 (1).txt").exists());
        job.cancel();
        let outcome = job.wait();
        assert!(
            outcome.cancelled && outcome.problems.is_empty(),
            "{}",
            texts(&outcome)
        );
        assert_eq!(tree(&into), ["1 (1).txt: one", "1.txt: was there"]);
        assert_eq!(outcome.made, [into.join("1 (1).txt")], "for Undo");
        assert!(f.path("src/2 folder").join(STUCK).exists());
        assert!(f.path("src/3.txt").exists());
        fs::remove_file(into.join("1 (1).txt")).unwrap();
    }
    // The one that was moved whole is gone from where it was.
    assert_eq!(f.path("src/1.txt").exists(), tasks.len() == 1);
}

#[test]
fn what_vanishes_on_the_way_is_said_and_the_rest_arrives() {
    let f = Fixture::new("vanishing");
    let (into, tasks) = where_copies_are_made(&f);
    for &task in tasks {
        f.write(&format!("src/1 folder/{VANISHING}"), "whole");
        f.write("src/1 folder/z.txt", "z");
        f.write("src/2.txt", "two");
        f.write("src/3.txt", "three");
        let mut transfer = copying(&f, &["src/1 folder", "src/2.txt", "src/3.txt"], "x");
        transfer.into.clone_from(&into);
        let job = f.engine.start(task(transfer), false);
        until("a copy under way", || {
            tree(&into).iter().any(|line| line.contains(VANISHING))
        });
        fs::remove_file(f.path("src/2.txt")).unwrap();
        fs::remove_file(f.path("src/1 folder").join(VANISHING)).unwrap();
        let outcome = job.wait();
        let mut said: Vec<&Path> = outcome.problems.iter().map(|one| &*one.path).collect();
        said.sort_unstable();
        // The folder is no longer the one that was copied, so a move keeps it.
        let changed = f.path("src/1 folder");
        let gone = f.path("src/2.txt");
        let kept = f.path("src/3.txt").exists();
        let expected = if kept {
            &[&*gone][..]
        } else {
            &[&*changed, &*gone]
        };
        assert_eq!(said, expected, "{}", texts(&outcome));
        let whole = [
            "1 folder/",
            &format!("1 folder/{VANISHING}: whole"),
            "1 folder/z.txt: z",
            "3.txt: three",
        ];
        assert_eq!(tree(&into), whole);
        fs::remove_dir_all(into.join("1 folder")).unwrap();
        fs::remove_file(into.join("3.txt")).unwrap();
    }
    assert_eq!(tree(&f.path("src")), ["1 folder/", "1 folder/z.txt: z"]);
}

/// The program itself ends, and not only the job: nobody is there to take away what is half done.
#[test]
fn killed_in_the_middle_no_name_has_half_a_file() {
    const HERE: &str = "MAIA_TEST_KILLED";
    let content = |name: &str| format!("{name}\n").repeat(400);
    if let Some(here) = std::env::var_os(HERE) {
        let here = Path::new(&here);
        let mut sources = Vec::new();
        for entry in fs::read_dir(here.join("src")).unwrap() {
            sources.push(entry.unwrap().path());
        }
        let trash = Trash::at(&here.join("trash"), &[]);
        let engine = Engine::new(trash, Tools::system(), Wake::none());
        let copy = Task::Copy(Transfer::new(sources, here.join("dst")));
        engine.start(copy, false).wait();
        return;
    }
    let f = Fixture::new("killed");
    let names: Vec<String> = (0..4000).map(|n| format!("{n}.txt")).collect();
    for name in &names {
        f.write(&format!("src/{name}"), &content(name));
    }
    let (mut ended, mut hidden) = (0, 0);
    // How far it is when it ends hangs on the speed of the machine, so what was too late or caught
    // nothing half done does not count.
    for _ in 0..50 {
        f.folder("dst");
        let cancel = Cancel::new();
        let child = Tool::program(&std::env::current_exe().unwrap()).unwrap();
        let test = "transfer::tests::killed_in_the_middle_no_name_has_half_a_file";
        let child = child.args(["--exact", test]).env(HERE, f.root());
        let child = child.cancel(&cancel);
        let there = || fs::read_dir(f.path("dst")).unwrap().count();
        std::thread::scope(|scope| {
            let ran = scope.spawn(|| child.run());
            until("some of them", || there() > 1100);
            cancel.cancel();
            ended += usize::from(ran.join().unwrap().is_err());
        });
        for entry in fs::read_dir(f.path("dst")).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if maia_base::names::is_part(name.as_bytes()) {
                hidden += 1;
            } else {
                assert_eq!(f.read(&format!("dst/{name}")), content(&name));
            }
        }
        fs::remove_dir_all(f.path("dst")).unwrap();
        if ended >= 3 && hidden > 0 {
            break;
        }
    }
    assert!(ended >= 3 && hidden > 0, "{ended} ended, {hidden} hidden");
    for name in &names {
        assert_eq!(f.read(&format!("src/{name}")), content(name));
    }
}

#[test]
fn many_small_files_are_copied_in_their_order() {
    let f = Fixture::new("many");
    let names: Vec<String> = (0..300).map(|n| format!("src/{n}.txt")).collect();
    for name in &names {
        f.write(name, name);
    }
    // Two of one name, from two folders.
    f.write("other/7.txt", "the other seven");
    let mut all: Vec<&str> = names.iter().map(String::as_str).collect();
    all.push("other/7.txt");
    f.folder("dst");
    let outcome = f.run(Task::Copy(copying(&f, &all, "dst")));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(outcome.made.len(), 301);
    assert_eq!(f.read("dst/299.txt"), "src/299.txt");
    assert_eq!(
        (f.read("dst/7.txt"), f.read("dst/7 (1).txt")),
        ("src/7.txt".into(), "the other seven".into())
    );
}

#[test]
fn sorted_into_folders_made_for_them() {
    let f = Fixture::new("sort");
    f.write("a.png", "a");
    f.write("b.pdf", "b");
    f.write("Pictures/a.png", "another");
    let moves = [
        ("a.png", "Pictures"),
        ("b.pdf", "Documents/2026"),
        ("gone.zip", "Archives"),
    ];
    let moves = moves.map(|(file, folder)| (f.path(file), f.path(folder)));
    let before = f.tree();
    let outcome = f.run(Task::Sort {
        moves: moves.into(),
        what: "x by kind".into(),
    });
    assert_eq!(outcome.problems.len(), 1);
    let made = vec![f.path("Documents"), f.path("Documents/2026")];
    let Kind::Sorted(pairs, folders) = kind(&outcome) else {
        panic!("{outcome:?}")
    };
    assert_eq!(
        (pairs.len(), folders),
        (2, made),
        "without the one nothing went into"
    );
    assert_eq!(f.read("Pictures/a (1).png"), "a");
    let mut stack = crate::undo::Stack::default();
    stack.record(outcome.record.unwrap());
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
}

#[test]
fn a_sync_replaces_adds_and_removes_and_is_taken_back() {
    let f = Fixture::new("sync");
    f.write("from/a.txt", "new");
    f.write("from/more/b.txt", "b");
    f.write("to/a.txt", "old");
    f.write("to/extra.txt", "extra");
    let before = f.tree();
    let mut stack = crate::undo::Stack::default();
    let copies = ["a.txt", "more"].map(|name| (f.path("from").join(name), f.path("to").join(name)));
    let task = Task::Sync {
        copies: copies.into(),
        remove: vec![f.path("to/extra.txt")],
    };
    assert_eq!(task.label().doing(), "Syncing into to");
    f.done(task, &mut stack);
    assert_eq!(tree(&f.path("to")), tree(&f.path("from")));
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!(tree(&f.path("to")), tree(&f.path("from")));
}

#[test]
fn a_version_is_put_back_and_the_file_waits_in_the_trash() {
    let f = Fixture::new("put-back");
    f.write("snapshot/a.txt", "earlier");
    f.write("a.txt", "now");
    let before = f.tree();
    let mut stack = crate::undo::Stack::default();
    let put = |to: &str| Task::PutBack {
        version: f.path("snapshot/a.txt"),
        to: f.path(to),
    };
    assert_eq!(put("a.txt").label().change(), "Restore a.txt");
    f.done(put("a.txt"), &mut stack);
    assert_eq!(f.read("a.txt"), "earlier");
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
    f.done(put("b.txt"), &mut stack);
    assert_eq!(
        (f.read("a.txt"), f.read("b.txt")),
        ("now".into(), "earlier".into())
    );
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
}

/// Replaces "a.txt" below `top`, which is a disk of its own, with a copy of another one, and says
/// what came of it, what "a.txt" is then and how much is in the trash.
fn replaced_at(f: &Fixture, top: &str) -> (Outcome, Option<String>, String, usize) {
    f.write(&format!("{top}/in/a.txt"), "old");
    f.write("src/a.txt", "new");
    let trash = Trash::at(&f.path("Trash"), &[f.path(top)]);
    let engine = Engine::new(trash.clone(), Tools::system(), Wake::none());
    let task = all(
        copying(f, &["src/a.txt"], &format!("{top}/in")),
        Conflict::Replace,
    );
    let task = Task::Copy(task);
    let outcome = engine.start(task.clone(), false).wait();
    let said = task.said(&outcome);
    let now = f.read(&format!("{top}/in/a.txt"));
    (outcome, said, now, trash.list().len())
}

#[test]
fn what_cannot_go_to_the_trash_just_now_is_not_replaced() {
    let f = Fixture::new("trash-broken");
    // A disk that is full, and one where something else has the name of the trash.
    fs::create_dir(f.path("blocked")).unwrap();
    fs::write(on_disk(&f.path("blocked")), "in the way").unwrap();
    for top in [FULL, "blocked"] {
        let (outcome, _, now, trashed) = replaced_at(&f, top);
        assert_eq!((now.as_str(), trashed), ("old", 0), "{top}");
        assert!(texts(&outcome).contains("the trash of its disk can't be used"));
        assert!(outcome.remarks.is_empty() && outcome.record.is_none());
        let left = fs::read_dir(f.path(top).join("in")).unwrap().count();
        assert_eq!(left, 1, "{top}: nothing half done");
    }
}

/// A disk without a trash with "a.txt" on it, and "a.txt" and "b.txt" that are to go there.
fn without_a_trash(name: &str) -> (Fixture, Engine) {
    let f = Fixture::new(name);
    f.write("disk/in/a.txt", "old");
    f.write("disk/src/a.txt", "new");
    f.write("disk/src/b.txt", "b");
    let trash = Trash::missing_at(&f.path("Trash"), &[f.path("disk")]);
    let engine = Engine::new(trash, Tools::system(), Wake::none());
    (f, engine)
}

#[test]
fn what_the_person_was_not_told_of_is_not_deleted_for_something_else() {
    let (f, engine) = without_a_trash("untold");
    let old = f.path("disk/in/a.txt");
    for task in [Task::Copy, Task::Move] {
        f.write("disk/src/b.txt", "b");
        let both = copying(&f, &["disk/src/a.txt", "disk/src/b.txt"], "disk/in");
        let outcome = engine
            .start(task(all(both, Conflict::Replace)), false)
            .wait();
        assert_eq!(outcome.problems.len(), 1, "{outcome:?}");
        assert!(
            texts(&outcome).contains("it was not replaced"),
            "{outcome:?}"
        );
        assert_eq!(
            (read(&old), f.read("disk/src/a.txt")),
            ("old".into(), "new".into())
        );
        // The others go on.
        assert_eq!(f.read("disk/in/b.txt"), "b");
        assert_eq!(fs::read_dir(f.path("disk/in")).unwrap().count(), 2);
        fs::remove_file(f.path("disk/in/b.txt")).unwrap();
    }
}

#[test]
fn a_question_tells_where_there_is_no_trash_and_the_answer_holds() {
    let (f, engine) = without_a_trash("told");
    for (into, is_told) in [("here", false), ("disk/in", true)] {
        f.write(&format!("{into}/a.txt"), "old");
        let task = Task::Copy(all(copying(&f, &["disk/src/a.txt"], into), Conflict::Ask));
        let job = engine.start(task.clone(), false);
        let mut asked = None;
        until("the question", || {
            if let Phase::Asking(clash) = job.progress().phase {
                asked = Some(clash);
            }
            asked.is_some()
        });
        assert_eq!(!asked.unwrap().no_trash.is_empty(), is_told, "{into}");
        job.answer(Answer {
            conflict: Conflict::Replace,
            for_all: false,
        });
        let outcome = job.wait();
        assert!(outcome.is_ok(), "{}", texts(&outcome));
        assert_eq!(f.read(&format!("{into}/a.txt")), "new");
        assert_eq!(engine.trash().list().len(), 1);
        let said = task.said(&outcome).unwrap();
        let gone = "The old “a.txt” was not kept";
        assert_eq!(said.contains(gone), is_told, "{said}");
        // Where the old one is deleted, the new one has to be more than in memory before.
        let copied = lock(&COPIED);
        let last = copied
            .iter()
            .rfind(|(from, _)| *from == f.path("disk/src/a.txt"));
        assert_eq!(last.unwrap().1, is_told, "{into}");
    }
}

#[test]
fn a_job_that_would_delete_what_it_replaces_waits_for_the_person_to_know() {
    let (f, engine) = without_a_trash("sync-untold");
    let to = f.path("disk/in/a.txt");
    let sync = |name: &str| Task::Sync {
        copies: vec![(f.path("disk/src/a.txt"), f.path("disk/in").join(name))],
        remove: Vec::new(),
    };
    let put_back = Task::PutBack {
        version: f.path("disk/src/a.txt"),
        to: to.clone(),
    };
    for task in [sync("a.txt"), put_back] {
        fs::write(&to, "old").unwrap();
        let refused = engine.start(task.clone(), false).wait();
        assert!(!refused.is_ok() && !refused.unkept.is_empty());
        assert_eq!(read(&to), "old");
        let done = engine.start_told(task, false, refused.unkept).wait();
        assert!(done.is_ok() && done.unkept.is_empty(), "{}", texts(&done));
        assert_eq!(read(&to), "new");
    }
    // Nothing is replaced, so there is nothing to tell.
    assert!(engine.start(sync("new.txt"), false).wait().is_ok());
}

/// Windows moves no folder that is worked in.
#[cfg(unix)]
#[test]
fn a_move_keeps_the_original_when_the_folder_it_merges_into_moves_away() {
    let f = Fixture::new("merge-moved");
    let Some(far) = f.other_disk() else {
        return;
    };
    let from = far.join("box/sub").join(FOLLOWING);
    write(&from, "the only one");
    f.write(&format!("to/box/sub/{FOLLOWING}"), "older");
    let transfer = Transfer::new(vec![far.join("box")], f.path("to"));
    let task = Task::Move(all(transfer, Conflict::Merge));
    let job = f.engine.start(task, false);
    let sub = f.path("to/box/sub");
    until("the copy to begin", || {
        fs::read_dir(&sub).unwrap().count() == 2
    });
    // The copy waits for this.
    fs::rename(&sub, f.path("to/box").join(ELSEWHERE)).unwrap();
    let outcome = job.wait();
    assert_eq!(read(&from), "the only one");
    assert!(texts(&outcome).contains("the original was kept"));
    let older = f.read(&format!("to/box/{ELSEWHERE}/{FOLLOWING}"));
    assert_eq!(older, "older");
}

#[test]
fn a_mirror_keeps_what_it_just_copied_under_another_spelling_of_its_name() {
    let f = Fixture::new("spelling");
    f.write("here/Photo.jpg", "new");
    f.write("here/Album/1.jpg", "new");
    f.write("there/photo.jpg", "old");
    f.write("there/album/1.jpg", "old");
    f.write("there/extra.txt", "extra");
    let pair = |name: &str, there: &str| (f.path("here").join(name), f.path("there").join(there));
    // The plan has the new names as well. On a disk that takes them for the old ones a copy ends
    // up under those, so here it goes there at once.
    let copies = vec![pair("Photo.jpg", "photo.jpg"), pair("Album", "album")];
    let remove = ["photo.jpg", "album", "extra.txt"].map(|name| f.path("there").join(name));
    let outcome = f.run(Task::Sync {
        copies,
        remove: remove.to_vec(),
    });
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(
        tree(&f.path("there")),
        ["album/", "album/1.jpg: new", "photo.jpg: new"]
    );
    let kept: Vec<_> = outcome
        .remarks
        .iter()
        .map(|it| (&it.path, it.what))
        .collect();
    assert_eq!(
        kept,
        [(&remove[0], Note::Arrived), (&remove[1], Note::Arrived)]
    );
    let trashed: Vec<_> = f.trash.list().into_iter().map(|it| it.original).collect();
    assert!(trashed.contains(&remove[2]) && trashed.len() == 3);
}

/// A disk without case, and "src" with files and folders that only case tells apart.
fn spelled_alike(name: &str) -> Option<(Fixture, PathBuf)> {
    let (f, disk) = Fixture::caseless(name)?;
    for name in [
        "box/a", "box/A", "box/b/x", "box/B/x", "box/c", "box/C/x", "box/dot", "box/dot.",
    ] {
        f.write(&format!("src/{name}"), name);
    }
    Some((f, disk))
}

/// What is in all files below `at`, sorted: nothing may be missing, whatever its name is.
fn contents(at: &Path) -> Vec<String> {
    let files = tree(at).into_iter();
    let mut texts: Vec<_> = files
        .filter_map(|line| Some(line.split_once(": ")?.1.to_owned()))
        .collect();
    texts.sort();
    texts
}

const ALIKE: [&str; 8] = [
    "box/A", "box/B/x", "box/C/x", "box/a", "box/b/x", "box/c", "box/dot", "box/dot.",
];

fn renamed(outcome: &Outcome) -> usize {
    let these = outcome.remarks.iter();
    these.filter(|remark| remark.what == Note::Renamed).count()
}

#[test]
fn names_that_a_disk_takes_for_one_all_arrive() {
    let Some((f, disk)) = spelled_alike("alike") else {
        return;
    };
    // The disk is what it says.
    write(&disk.join("Try"), "x");
    assert_eq!(read(&disk.join("try.")), "x");
    assert!(fs::create_dir(disk.join("TRY")).is_err());
    fs::remove_file(disk.join("TRY")).unwrap();

    let sources = vec![f.path("src/box")];
    // Into a new folder.
    let outcome = f.run(Task::Copy(Transfer::new(sources.clone(), disk.clone())));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(contents(&disk.join("box")), ALIKE, "{:?}", tree(&disk));
    assert_eq!(renamed(&outcome), 4, "{:?}", outcome.remarks);
    // Into one that is there, but empty, and into that once more.
    fs::remove_dir_all(disk.join("box")).unwrap();
    fs::create_dir(disk.join("box")).unwrap();
    let into = Transfer::new(sources, disk.clone());
    let task = Task::Copy(all(into, Conflict::Merge));
    let outcome = f.run(task.clone());
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(contents(&disk.join("box")), ALIKE, "{:?}", tree(&disk));
    assert_eq!(renamed(&outcome), 4, "{:?}", outcome.remarks);
    assert!(outcome.record.is_some() && f.trash.list().is_empty());
    let outcome = f.run(task);
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    let now = contents(&disk.join("box"));
    let missing = ALIKE.iter().find(|&&text| !now.iter().any(|it| it == text));
    assert_eq!(missing, None, "{:?}", tree(&disk));
}

#[test]
fn a_move_to_a_disk_that_takes_two_names_for_one_loses_neither() {
    let Some((f, disk)) = spelled_alike("alike-moved") else {
        return;
    };
    fs::create_dir(disk.join("box")).unwrap();
    write(&disk.join("box/A"), "was there");
    let into = Transfer::new(vec![f.path("src/box")], disk.clone());
    let outcome = f.run(Task::Move(all(into, Conflict::Merge)));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert!(!f.path("src/box").exists());
    assert_eq!(contents(&disk.join("box")), ALIKE, "{:?}", tree(&disk));
    let trashed = f.trash.list();
    assert_eq!(trashed.len(), 1);
    assert_eq!(read(&trashed[0].file), "was there");
}

#[test]
fn things_of_one_name_from_two_places_do_not_replace_each_other() {
    let f = Fixture::new("two-places");
    let caseless = Fixture::caseless("two-places-alike");
    // The second has the name of the first in small letters, where that is the same.
    let mut disks = vec![(f.folder("into"), "Box", "Note")];
    disks.extend(
        caseless
            .iter()
            .map(|(_, disk)| (disk.clone(), "box", "note")),
    );
    let large = "x".repeat(3 << 20);
    for (into, folder, file) in disks {
        for conflict in [
            Conflict::Replace,
            Conflict::ReplaceOlder,
            Conflict::Skip,
            Conflict::Merge,
        ] {
            for (is_move, second) in [(false, ""), (true, ""), (false, &*large)] {
                write(&f.path("one/Note"), "first");
                write(&f.path(&format!("two/{file}")), &format!("second{second}"));
                write(&f.path("one/Box/in"), "first in");
                write(&f.path(&format!("two/{folder}/in")), "second in");
                let there = into.join("there");
                fs::create_dir(&there).unwrap();
                let sources = ["one/Note", &format!("two/{file}"), "one/Box"].map(|it| f.path(it));
                let mut sources = sources.to_vec();
                sources.push(f.path(&format!("two/{folder}")));
                let task = all(Transfer::new(sources, there.clone()), conflict.clone());
                let task = if is_move {
                    Task::Move(task)
                } else {
                    Task::Copy(task)
                };
                let outcome = f.run(task);
                let case = format!("{conflict:?} {is_move} {:?}", tree(&there));
                assert!(outcome.is_ok(), "{case}: {}", texts(&outcome));
                let mut expected = [
                    "first".to_owned(),
                    "first in".into(),
                    format!("second{second}").chars().take(10).collect(),
                    "second in".into(),
                ];
                let mut now = contents(&there);
                for text in &mut now {
                    text.truncate(10);
                }
                expected.sort();
                now.sort();
                assert_eq!(now, expected, "{case}");
                assert!(renamed(&outcome) >= 1, "{case}");
                assert!(f.trash.list().is_empty(), "{case}");
                fs::remove_dir_all(&there).unwrap();
            }
        }
    }
}

#[test]
fn a_mirror_says_what_its_disk_has_no_second_name_for() {
    let Some((f, disk)) = Fixture::caseless("mirror-alike") else {
        return;
    };
    let copies: Vec<_> = ["a", "A"]
        .map(|name| (f.write(&format!("here/{name}"), name), disk.join(name)))
        .to_vec();
    for was in [None, Some("old")] {
        if let Some(was) = was {
            write(&disk.join("a"), was);
        }
        let outcome = f.run(Task::Sync {
            copies: copies.clone(),
            remove: Vec::new(),
        });
        assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
        assert_eq!(outcome.problems[0].path, f.path("here/A"));
        assert!(texts(&outcome).contains("just copied has this name"));
        assert_eq!(read(&disk.join("a")), "a");
    }
    // The real thing that a sync meets there: the old spelling is to go.
    let new = f.write("here/Photo.jpg", "new");
    write(&disk.join("photo.jpg"), "old");
    let outcome = f.run(Task::Sync {
        copies: vec![(new, disk.join("Photo.jpg"))],
        remove: vec![disk.join("photo.jpg")],
    });
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(read(&disk.join("Photo.jpg")), "new");
    assert_eq!(outcome.remarks[0].what, Note::Arrived);
}

#[test]
fn a_sync_that_could_not_copy_everything_takes_nothing_away() {
    let f = Fixture::new("sync-short");
    // One file that got another name here, which the other side still has under the old one.
    f.write(&format!("here/{UNREADABLE}.txt"), "text");
    f.write("here/new.txt", "new");
    let old = f.write("there/old name.txt", "text");
    let (here, there) = (f.path("here"), f.path("there"));
    let plan = crate::compare::plan(&here, &there, &Cancel::new()).unwrap();
    let outcome = f.run(plan.task(true).unwrap());
    assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
    assert_eq!(tree(&there), ["new.txt: new", "old name.txt: text"]);
    let stayed: Vec<_> = outcome
        .remarks
        .iter()
        .map(|it| (&it.path, it.what))
        .collect();
    assert_eq!(stayed, [(&old, Note::Stayed)]);
    assert!(outcome.changed.gone.is_empty() && f.trash.list().is_empty());
}

#[test]
fn a_move_to_another_disk_that_is_not_whole_tells_what_it_did() {
    let f = Fixture::new("far-short");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    f.write("box/a.txt", "new a");
    f.write("box/b.txt", "b");
    if !pipe(&f.path("box/pipe")) {
        return;
    }
    write(&far.join("box/a.txt"), "old a");
    let transfer = all(Transfer::new(vec![f.path("box")], &far), Conflict::Merge);
    let outcome = f.run(Task::Move(transfer));
    assert_eq!(outcome.problems.len(), 2, "{}", texts(&outcome));
    assert_eq!(f.read("box/a.txt"), "new a", "the original was kept");
    assert_eq!(read(&far.join("box/a.txt")), "new a");
    assert_eq!(outcome.changed.arrived, [far.join("box")]);
    assert!(outcome.changed.left.is_empty() && outcome.record.is_none());
}

#[test]
fn what_a_disk_that_is_a_program_did_not_keep_stays_where_it_was() {
    let Some((f, disk)) = Fixture::caseless("not-kept") else {
        return;
    };
    let full = f.write("full.txt", REFUSED);
    let good = f.write("good.txt", "good");
    for (task, stays) in [(Task::Copy as Way, true), (Task::Move, false)] {
        let transfer = Transfer::new(vec![full.clone(), good.clone()], &disk);
        let outcome = f.run(task(all(transfer, Conflict::Replace)));
        assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
        assert_eq!(outcome.problems[0].path, full);
        assert_eq!(read(&full), REFUSED);
        assert_eq!(good.exists(), stays);
        assert!(!disk.join("full.txt").exists());
        assert_eq!(read(&disk.join("good.txt")), "good");
    }
}

#[test]
fn what_is_named_twice_goes_once() {
    let f = Fixture::new("twice");
    let mut places = vec![f.folder("to")];
    places.extend(f.other_disk().cloned());
    for to in places {
        let path = f.write("a.txt", "a");
        let twice = Transfer::new(vec![path.clone(), path], &to);
        let outcome = f.run(Task::Move(twice));
        assert!(outcome.is_ok(), "{}", texts(&outcome));
        assert_eq!(tree(&to), ["a.txt: a"]);
    }
}

/// A disk about to die, or a server that is gone, can say so by an end that comes too early.
#[test]
fn a_file_that_ends_before_its_length_is_no_copy_and_stays() {
    let Some((f, disk)) = Fixture::caseless("broken-off") else {
        return;
    };
    // One that is read at once, and one that the kernel copies.
    for times in [2_000, 40_000] {
        let text = BROKEN_OFF.repeat(times);
        let from = disk.join("film");
        fs::write(&from, &text).unwrap();
        for (task, check) in [
            (Task::Copy as Way, false),
            (Task::Copy, true),
            (Task::Move, false),
        ] {
            let transfer = Transfer::new(vec![from.clone()], f.root());
            let outcome = f.engine.start(task(transfer), check).wait();
            assert_eq!(outcome.problems.len(), 1, "{}", texts(&outcome));
            assert_eq!(f.tree(), [""; 0]);
            assert_eq!(fs::metadata(&from).unwrap().len(), text.len() as u64);
        }
    }
}

/// The copy and what it is held against must not both rest on what the disk says of holes.
#[test]
fn a_check_does_not_believe_in_holes() {
    let Some((f, disk)) = Fixture::caseless("no-hole") else {
        return;
    };
    let text = NO_HOLE.repeat(40_000);
    fs::write(disk.join("film"), &text).unwrap();
    let transfer = Transfer::new(vec![disk.join("film")], f.root());
    let outcome = f.engine.start(Task::Copy(transfer), true).wait();
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert!(f.read("film") == text, "it has zeros in it");
}

#[test]
fn a_folder_does_not_go_into_itself_under_another_spelling() {
    let Some((f, disk)) = Fixture::caseless("itself-alike") else {
        return;
    };
    write(&disk.join("Box/in/a"), "a");
    let before = tree(&disk);
    for task in [Task::Copy, Task::Move] {
        let outcome = f.run(task(Transfer::new(
            vec![disk.join("Box")],
            disk.join("box/in"),
        )));
        assert_eq!(outcome.problems.len(), 1, "{:?}", outcome.problems);
        assert_eq!(tree(&disk), before);
    }
}

#[test]
fn what_goes_where_something_left_for_another_disk_does_not_meet_it_under_another_spelling() {
    let Some((f, disk)) = Fixture::caseless("way-alike") else {
        return;
    };
    write(&disk.join("Note"), "first");
    write(&f.path("note"), "second");
    let pairs = vec![
        (disk.join("Note"), f.path("gone")),
        (f.path("note"), disk.join("note")),
    ];
    let change = Change {
        label: "Move 2 items".into(),
        kind: Kind::Move(pairs),
        left: Vec::new(),
    };
    let outcome = f.run(Task::Undo(Undoing {
        change,
        at: SystemTime::now(),
        again: true,
    }));
    assert!(outcome.is_ok(), "{}", texts(&outcome));
    assert_eq!(
        (f.read("gone"), read(&disk.join("note"))),
        ("first".into(), "second".into())
    );
}

#[test]
fn what_was_in_a_folder_is_not_taken_from_half_of_another_in_its_place() {
    let f = Fixture::new("half-in-place");
    let Some(far) = f.other_disk().cloned() else {
        return;
    };
    write(&far.join("photos/notes.txt"), "far");
    write(&far.join("photos/a.jpg"), "a");
    if !pipe(&far.join("photos/pipe")) {
        return;
    }
    f.write("photos/notes.txt", "near");
    f.write("photos/keep.txt", "keep");
    let sources = vec![far.join("photos"), f.path("photos/notes.txt")];
    let mut both = Transfer::new(sources, f.root());
    both.otherwise = Conflict::Replace;
    let outcome = f.run(Task::Move(both));
    assert!(
        texts(&outcome).contains("the folder it was in was replaced"),
        "{}",
        texts(&outcome)
    );
    assert_eq!(f.read("photos/notes.txt"), "far");
    assert!(!f.path("notes.txt").exists());
}

#[test]
fn a_folder_that_tells_case_takes_both_names() {
    // The disk around it does not, as where one folder of Windows is set to.
    let Some((f, disk)) = Fixture::caseless("tells-case") else {
        return;
    };
    let into = disk.join(TELLS_CASE);
    fs::create_dir(&into).unwrap();
    let names = ["A.txt", "a.txt"];
    for name in names {
        f.write(&format!("src/{name}"), name);
    }
    let sync = Task::Sync {
        copies: names
            .map(|name| (f.path("src").join(name), into.join(name)))
            .into(),
        remove: Vec::new(),
    };
    let done = f.run(sync);
    assert!(done.is_ok(), "{:?}", done.problems);
    for name in names {
        assert_eq!(read(&into.join(name)), name);
    }
}
