use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::fixture::Fixture;
use crate::job::{Outcome, Task};
use crate::rename::{Batch, Case, Edit, Fields, Problem, Rules};
use crate::undo::Stack;

fn rename(f: &Fixture, plan: &[(&str, &str)]) -> Outcome {
    let plan: Vec<(PathBuf, OsString)> = plan
        .iter()
        .map(|(from, to)| (f.path(from), (*to).into()))
        .collect();
    f.run(Task::Rename(plan))
}

#[test]
fn names_are_handed_on_in_a_line_and_round_a_circle() {
    let f = Fixture::new("rename");
    for name in ["a", "b", "c", "x", "y", "z", "alone"] {
        f.write(name, name);
    }
    let before = f.tree();
    // a to b to c to d, in the order that would lose most; x, y and z take each other's.
    let plan = [
        ("a", "b"),
        ("b", "c"),
        ("c", "d"),
        ("x", "y"),
        ("y", "z"),
        ("z", "x"),
        ("alone", "Alone"),
    ];
    let outcome = rename(&f, &plan);
    assert!(outcome.is_ok(), "{:?}", outcome.problems);
    let after = [
        "Alone: alone",
        "b: a",
        "c: b",
        "d: c",
        "x: z",
        "y: x",
        "z: y",
    ];
    assert_eq!(f.tree(), after);
    let mut stack = Stack::default();
    stack.record(outcome.record.unwrap());
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
    assert!(f.redo(&mut stack).is_ok());
    assert_eq!(f.tree(), after);
}

#[test]
fn a_taken_name_is_refused_and_so_are_those_that_wait_for_it() {
    let f = Fixture::new("taken");
    for name in ["a", "b", "c", "there"] {
        f.write(name, name);
    }
    // b cannot go, so its name is not free for a; c has nothing to do with it.
    let outcome = rename(
        &f,
        &[("a", "b"), ("b", "there"), ("c", "free"), ("gone", "x")],
    );
    assert_eq!(f.tree(), ["a: a", "b: b", "free: c", "there: there"]);
    let texts: Vec<String> = outcome.problems.iter().map(|p| p.text.clone()).collect();
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert!(
        texts.iter().any(|text| text.contains("“there”")),
        "{texts:?}"
    );
    let Some(crate::undo::Record::New(change)) = outcome.record else {
        panic!("no record")
    };
    assert_eq!(change.kind.count(), 1, "only the one that was renamed");
    for bad in ["", ".", "..", "a/b"] {
        let outcome = rename(&f, &[("a", bad)]);
        assert!(outcome.problems.len() == 1 && outcome.record.is_none());
    }
    assert!(rename(&f, &[("a", "a")]).record.is_none());
}

#[test]
fn a_name_does_not_lead_to_another_folder() {
    let f = Fixture::new("leads-away");
    f.write("a", "a");
    f.folder("sub");
    f.folder("here");
    for name in ["sub/a", "../a", "..", "", "here/../b"] {
        let outcome = rename(&f, &[("a", name)]);
        assert_eq!(outcome.problems.len(), 1, "{name}");
    }
    assert_eq!(f.tree(), ["a: a", "here/", "sub/"]);
}

#[test]
fn a_circle_that_breaks_leaves_every_file() {
    let f = Fixture::new("circle");
    f.write("a", "a");
    f.write("b", "b");
    // Two want the same name: one gets it, the other stays.
    let outcome = rename(&f, &[("a", "c"), ("b", "c")]);
    assert_eq!(outcome.problems.len(), 1);
    assert_eq!(f.tree(), ["b: b", "c: a"]);
}

#[test]
fn a_name_can_change_only_its_large_and_small_letters() {
    let f = Fixture::new("rename-case");
    f.write("a.txt", "a");
    f.write("box/x", "x");
    let mut stack = Stack::default();
    let pairs = [("a.txt", "A.TXT"), ("box", "Box")];
    let pairs = pairs.map(|(from, to)| (f.path(from), to.into())).to_vec();
    f.done(Task::Rename(pairs), &mut stack);
    assert_eq!(f.tree(), ["A.TXT: a", "Box/", "Box/x: x"]);
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), ["a.txt: a", "box/", "box/x: x"]);
    assert_eq!(f.trash.list().len(), 0);
}

/// Numbers that move up by one, while the letters before them get small.
#[test]
fn a_name_that_is_given_up_is_waited_for_however_it_is_written() {
    let f = Fixture::new("rename-alike");
    let other = Fixture::caseless("rename-alike");
    let disks = [
        Some((&f, f.root())),
        other.as_ref().map(|(f, at)| (f, &**at)),
    ];
    for (f, at) in disks.into_iter().flatten() {
        let go = |plan: &[(&str, &str)]| {
            let plan = plan.iter().map(|(from, to)| (at.join(from), (*to).into()));
            f.run(Task::Rename(plan.collect()))
        };
        let there = || {
            let inside = std::fs::read_dir(at).unwrap().flatten();
            let text = |path: PathBuf| std::fs::read_to_string(path).unwrap();
            let mut there: Vec<_> = inside
                .map(|entry| (entry.file_name().into_string().unwrap(), text(entry.path())))
                .collect();
            there.sort();
            there
        };
        let is = |expected: [(&str, &str); 3]| {
            let expected = expected.map(|(name, text)| (name.to_owned(), text.to_owned()));
            assert_eq!(there(), expected);
        };
        for name in ["IMG1", "IMG2", "IMG3"] {
            std::fs::write(at.join(name), name).unwrap();
        }
        let outcome = go(&[("IMG1", "img2"), ("IMG2", "img3"), ("IMG3", "img4")]);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        is([("img2", "IMG1"), ("img3", "IMG2"), ("img4", "IMG3")]);
        // And round.
        let outcome = go(&[("img2", "Img3"), ("img3", "Img2")]);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        is([("Img2", "IMG2"), ("Img3", "IMG1"), ("img4", "IMG3")]);
    }
    // Who wants the very name comes before who wants one like it.
    f.write("x", "x");
    f.write("y", "y");
    f.write("z", "z");
    let known = f.path("Y").exists();
    let outcome = rename(&f, &[("x", "Y"), ("y", "z"), ("z", "y")]);
    if !known {
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!([f.read("Y"), f.read("z"), f.read("y")], ["x", "y", "z"]);
    }
}

#[test]
fn letters_that_a_disk_takes_for_one_can_change_into_each_other() {
    // The disk itself takes them for one on a Mac: also those that are written with an accent of
    // their own.
    let f = Fixture::new("rename-accent");
    let mut names = vec![("\u{c9}lan.txt", "\u{e9}lan.txt")];
    let is_one = |f: &Fixture| {
        let there = f.write("e\u{301}", "x");
        let is_one = f.path("\u{e9}").exists();
        std::fs::remove_file(there).unwrap();
        is_one
    };
    if is_one(&f) {
        names.push(("cafe\u{301}", "caf\u{e9}"));
    }
    let other = Fixture::caseless("rename-accent");
    let disks = [
        Some((&f, f.root())),
        other.as_ref().map(|(f, at)| (f, &**at)),
    ];
    for (f, at) in disks.into_iter().flatten() {
        for (from, to) in &names {
            std::fs::write(at.join(from), "x").unwrap();
            let outcome = f.run(Task::Rename(vec![(at.join(from), (*to).into())]));
            assert!(outcome.is_ok(), "{:?}", outcome.problems);
            let inside = std::fs::read_dir(at).unwrap().flatten();
            let inside: Vec<OsString> = inside.map(|entry| entry.file_name()).collect();
            assert_eq!(inside, [OsString::from(to)]);
            std::fs::remove_file(at.join(to)).unwrap();
        }
    }
}

/// As for what was found by a search, where only the disk can say what is there.
#[test]
fn a_name_that_only_the_file_itself_has_is_not_taken() {
    let f = Fixture::new("rename-itself");
    let other = Fixture::caseless("rename-itself");
    let disks = [
        Some((&f, f.root())),
        other.as_ref().map(|(f, at)| (f, &**at)),
    ];
    for (f, at) in disks.into_iter().flatten() {
        let problems = |names: &[&str], case| {
            let mut batch = Batch::new(names.iter().map(|name| (at.join(name), false)));
            let rules = Rules {
                case: Some(case),
                ..Rules::default()
            };
            batch.set_rules(rules, &|path| path.symlink_metadata().is_ok());
            let problems = batch.rows().iter().map(|row| row.problem);
            problems.collect::<Vec<_>>()
        };
        std::fs::write(at.join("photo"), "x").unwrap();
        std::fs::write(at.join("Beach"), "x").unwrap();
        assert_eq!(problems(&["photo", "Beach"], Case::Upper), [None, None]);
        // Where the two are two, the other one is in the way.
        if f.root() == at && !at.join("BEACH").exists() {
            std::fs::write(at.join("BEACH"), "x").unwrap();
            let found = problems(&["photo", "Beach"], Case::Upper);
            assert_eq!(found, [None, Some(Problem::Taken)]);
        }
    }
}

#[test]
fn a_name_like_the_one_of_another_file_is_not_waited_for() {
    let f = Fixture::new("rename-apart");
    for name in ["b", "c"] {
        f.write(name, name);
    }
    if f.path("C").exists() {
        return;
    }
    f.write("C", "somebody else's");
    let before = f.tree();
    // "C" is not the name of "c" here, so neither can go, and neither gets a name nobody chose.
    let outcome = rename(&f, &[("b", "C"), ("c", "b")]);
    assert_eq!(outcome.problems.len(), 2, "{:?}", outcome.problems);
    assert_eq!(f.tree(), before);
    assert!(outcome.record.is_none());
    // The one that can go does.
    let outcome = rename(&f, &[("c", "B"), ("b", "C")]);
    assert_eq!(outcome.problems.len(), 1, "{:?}", outcome.problems);
    assert_eq!(f.tree(), ["B: c", "C: somebody else's", "b: b"]);
    let mut stack = Stack::default();
    stack.record(outcome.record.unwrap());
    assert!(f.undo(&mut stack).is_ok());
    assert_eq!(f.tree(), before);
}

#[test]
fn a_name_is_free_only_when_its_file_gets_another_one() {
    let f = Fixture::new("rename-kept");
    let other = Fixture::caseless("rename-kept");
    let disks = [
        Some((&f, f.root())),
        other.as_ref().map(|(f, at)| (f, &**at)),
    ];
    for (f, at) in disks.into_iter().flatten() {
        let [first, second] = ["x1", "b"].map(|name| at.join(name));
        std::fs::write(&second, "b").unwrap();
        let is_one = at.join("B").exists();
        // By what the disk says, and by a list of the folder, which knows no other letters.
        let by_disk = |path: &Path| path.symlink_metadata().is_ok();
        let by_list = |path: &Path| path == first || path == second;
        for (wanted, kept) in [("B", "b"), ("b", "B"), ("B", "c"), ("b", "c")] {
            for path in [&first, &second] {
                std::fs::write(path, "x").unwrap();
            }
            let is_free = !is_one || kept == "c";
            let mut names = Fields::new([&first, &second].map(|path| (path.clone(), false)));
            for taken in [&by_disk as &dyn Fn(&Path) -> bool, &by_list] {
                names.edit(Edit::SelectAll);
                names.paste(&format!("{wanted}\n{kept}")).unwrap();
                let expected = (!is_free).then_some(Problem::Taken);
                assert_eq!(names.problems(taken), [expected, None], "{wanted}, {kept}");
            }
            // The job says the same.
            let outcome = f.run(Task::Rename(names.plan()));
            assert_eq!(outcome.is_ok(), is_free, "{:?}", outcome.problems);
            for entry in std::fs::read_dir(at).unwrap().flatten() {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }
    }
}

/// The dialog asks for every row, each time the rules change, on the thread that draws.
#[test]
fn what_the_disk_said_about_two_names_is_not_asked_again() {
    let Some((_f, at)) = Fixture::caseless("rename-asked") else {
        return;
    };
    let paths = ["photo", "beach"].map(|name| at.join(name));
    for path in &paths {
        std::fs::write(path, "x").unwrap();
    }
    let asked = Cell::new(0);
    let taken = |path: &Path| {
        asked.set(asked.get() + 1);
        path.symlink_metadata().is_ok()
    };
    let mut batch = Batch::new(paths.iter().map(|path| (path.clone(), false)));
    let mut problems = |case| {
        let rules = Rules {
            case,
            ..Rules::default()
        };
        batch.set_rules(rules, &taken);
        let problems = batch.rows().iter().map(|row| row.problem);
        problems.collect::<Vec<_>>()
    };
    assert_eq!(problems(Some(Case::Upper)), [None, None]);
    assert_eq!(asked.get(), 2);
    assert_eq!(problems(None), [None, None]);
    assert_eq!(problems(Some(Case::Upper)), [None, None]);
    assert_eq!(asked.get(), 2);
}

/// Two names of one file, which the job does not take for one name in other letters.
#[test]
fn another_name_of_the_same_file_is_taken() {
    let f = Fixture::new("rename-linked");
    f.write("photo", "x");
    if std::fs::hard_link(f.path("photo"), f.path("PHOTO")).is_err() {
        // The disk has it already, or has no second names.
        return;
    }
    let mut names = Fields::new([(f.path("photo"), false)]);
    names.edit(Edit::SelectAll);
    names.paste("PHOTO").unwrap();
    let taken = |path: &Path| path.symlink_metadata().is_ok();
    assert_eq!(names.problems(&taken), [Some(Problem::Taken)]);
    assert_eq!(f.run(Task::Rename(names.plan())).problems.len(), 1);
    assert_eq!(f.tree(), ["PHOTO: x", "photo: x"]);
}
