use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use maia_base::Wake;

use super::*;
use crate::testing::Fixture;

fn read_at(at: &Fixture) -> Status {
    read(&at.repository(), Ignored::Listed).expect("a status")
}

/// A work tree with one change of every kind: a merge conflict, a modification, a staged new
/// file, an untracked file, a staged deletion, a rename and a change two folders down.
fn every_kind(at: &Fixture) {
    for (path, text) in [
        ("keep.txt", "same\n"),
        ("mod.txt", "one\n"),
        ("old.txt", "to be renamed\n"),
        ("gone.txt", "to be removed\n"),
        ("sub/inner/deep.txt", "deep\n"),
        ("sub.txt", "beside a folder of that name\n"),
    ] {
        at.write(path, text);
    }
    at.commit("conflict.txt", "base\n", "Base");
    at.git(&["checkout", "-qb", "other"]);
    at.commit("conflict.txt", "theirs\n", "Theirs");
    at.git(&["checkout", "-q", "main"]);
    at.commit("conflict.txt", "ours\n", "Ours");
    at.git_fails(&["merge", "-q", "other"]);
    at.write("mod.txt", "two\n");
    at.write("staged.txt", "new\n");
    at.git(&["add", "staged.txt"]);
    at.write("new.txt", "untracked\n");
    at.git(&["rm", "-q", "gone.txt"]);
    at.git(&["mv", "old.txt", "renamed.txt"]);
    at.write("sub/inner/deep.txt", "deeper\n");
}

#[test]
fn every_kind_of_change_has_its_mark() {
    let at = Fixture::new();
    every_kind(&at);
    let status = read_at(&at);
    assert_eq!((status.root(), status.branch()), (at.root(), "main"));
    let mark = |path: &str| status.mark(&at.root().join(path));
    for (path, expected) in [
        ("conflict.txt", Some(Mark::Conflict)),
        ("mod.txt", Some(Mark::Modified)),
        ("staged.txt", Some(Mark::Staged)),
        ("new.txt", Some(Mark::Untracked)),
        ("gone.txt", Some(Mark::Deleted)),
        ("renamed.txt", Some(Mark::Renamed)),
        ("old.txt", None),
        ("sub/inner/deep.txt", Some(Mark::Modified)),
        ("sub", Some(Mark::Inside)),
        ("sub/inner", Some(Mark::Inside)),
        ("sub.txt", None),
        ("sub/in", None),
        ("keep.txt", None),
        ("", None),
    ] {
        assert_eq!(mark(path), expected, "{path}");
    }
    assert_eq!(status.mark(&at.outside("bin")), None);
    let sub = status.folder(&at.root().join("sub"));
    assert_eq!(sub.mark(b"inner"), Some(Mark::Inside));
    assert_eq!(sub.mark(b"inner/deep.txt"), Some(Mark::Modified));
    assert_eq!(sub.mark(b"mod.txt"), None, "that one is a folder up");
}

#[test]
fn marks_follow_the_path_the_person_took() {
    let at = Fixture::new();
    at.commit("sub/a.txt", "one\n", "Start");
    at.write("sub/a.txt", "two\n");
    let link = at.outside("link");
    if !maia_testkit::link(at.root(), &link) {
        return;
    }
    let repository = Repository::around(&link.join("sub"), &at.tools()).unwrap();
    let status = read(&repository, Ignored::Listed).unwrap();
    assert_eq!(status.root(), link);
    assert_eq!(status.mark(&link.join("sub/a.txt")), Some(Mark::Modified));
}

#[test]
fn a_repository_without_commits_names_its_branch() {
    let at = Fixture::new();
    at.write("a.txt", "a");
    let status = read_at(&at);
    assert_eq!(status.branch(), "main");
    assert_eq!(status.mark(&at.root().join("a.txt")), Some(Mark::Untracked));
}

#[test]
fn commits_to_push_and_pull_are_counted() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "1\n", "One");
    at.commit("a.txt", "2\n", "Two");
    at.git(&["branch", "theirs"]);
    at.git(&["reset", "-q", "--hard", &first]);
    at.commit("b.txt", "3\n", "Three");
    at.commit("b.txt", "4\n", "Four");
    at.git(&["branch", "-u", "theirs"]);
    let status = read_at(&at);
    assert_eq!((status.ahead(), status.behind()), (2, 1));
}

#[test]
fn ignored_things_are_known_as_far_as_they_say_something() {
    let at = Fixture::new();
    at.write(".gitignore", "node_modules/\n*.log\n");
    for i in 0..40 {
        at.write(&format!("node_modules/p{i}/index.js"), "");
    }
    at.write("src/debug.log", "");
    at.write("logs/a.log", "");
    at.commit("src/app.js", "", "Start");
    let status = read_at(&at);
    assert_eq!(status.ignored.len(), 3, "a folder is one entry");
    let root = at.root().to_path_buf();
    let is = |path: &str, shown: &str| status.is_ignored(&root.join(path), &root.join(shown));
    assert!(is("node_modules", ""));
    assert!(is("node_modules/p3/index.js", ""), "seen from above");
    assert!(is("src/debug.log", "src"));
    assert!(is("logs/a.log", "logs"));
    assert!(!is("src/app.js", "src"));
    assert!(!is("src/debug.log", "node_modules"), "not in that folder");
    assert!(
        !is("node_modules/p3", "node_modules"),
        "inside, none stands out"
    );
    let without = read(&at.repository(), Ignored::LeftOut).unwrap();
    assert!(!without.is_ignored(&root.join("node_modules"), &root));
}

#[test]
#[cfg(target_os = "linux")]
fn names_that_are_not_text_have_marks_too() {
    let at = Fixture::new();
    let name = maia_base::names::from_bytes(b"caf\xe9 \"x\"\n".to_vec());
    fs::write(at.root().join(&name), "x").unwrap();
    let status = read_at(&at);
    assert_eq!(status.mark(&at.root().join(name)), Some(Mark::Untracked));
}

#[test]
fn what_changed_in_a_submodule_is_inside_it() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    let other = at.outside("other");
    at.git(&["clone", "-q", ".", other.to_str().unwrap()]);
    at.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        other.to_str().unwrap(),
        "lib/part",
    ]);
    at.git(&["commit", "-qm", "With a part"]);
    let path = at.root().join("lib/part");
    assert_eq!(read_at(&at).mark(&path), None);
    at.write("lib/part/a.txt", "changed\n");
    let status = read_at(&at);
    assert_eq!(status.mark(&path), Some(Mark::Inside));
    assert_eq!(status.counts(), Counts::default(), "nothing to commit here");
    assert_eq!(status.mark(&at.root().join("lib")), Some(Mark::Inside));
}

#[test]
fn what_is_ignored_below_a_folder_is_listed_with_full_paths() {
    let at = Fixture::new();
    at.commit(".gitignore", "target/\n*.log\n", "Start");
    at.write("target/a", "x");
    at.write("sub/b.log", "x");
    at.write("sub/target/c", "x");
    let status = read_at(&at);
    let below = |folder: &str| {
        let mut found: Vec<_> = status.ignored_below(&at.root().join(folder)).collect();
        found.sort();
        found
    };
    let full = |name: &str| at.root().join(name);
    assert_eq!(below("sub"), [full("sub/b.log"), full("sub/target")]);
    assert_eq!(below("").len(), 3);
    assert!(below("target").is_empty(), "everything in it is");
}

#[test]
fn what_is_staged_and_what_is_not_is_counted() {
    let at = Fixture::new();
    every_kind(&at);
    let counts = read_at(&at).counts();
    let expected = Counts {
        paths: 7,
        staged: 3,
        unstaged: 4,
    };
    assert_eq!(counts, expected);
    at.write("staged.txt", "staged, and then changed again\n");
    let counts = read_at(&at).counts();
    assert_eq!((counts.paths, counts.staged, counts.unstaged), (7, 3, 5));
}

/// Waits until `check` holds for what the service knows, or fails.
fn until(mut check: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !check() {
        assert!(begun.elapsed() < Duration::from_secs(20), "it never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn views_see_changes_and_share_one_reading() {
    let at = Fixture::new();
    at.commit("sub/a.txt", "one\n", "Start");
    let inner = at.root().join("inner");
    fs::create_dir(&inner).unwrap();
    at.git_in(&inner, &["init", "-q", "-b", "within"]);
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let wake = Wake::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let statuses = Statuses::new(&at.tools(), Ignored::Listed, wake);
    let sub = at.root().join("sub");
    assert!(statuses.of(&sub).is_none());
    for folder in [at.root(), &sub, &inner, at.outside("").as_path()] {
        statuses.visit(folder);
    }
    until(|| statuses.of(&sub).is_some() && statuses.of(&inner).is_some());
    assert!(woken.load(Ordering::Relaxed) > 0);
    assert!(Arc::ptr_eq(
        &statuses.of(&sub).unwrap(),
        &statuses.of(at.root()).unwrap()
    ));
    assert_eq!(statuses.of(&inner).unwrap().branch(), "within");
    assert!(statuses.of(&at.outside("")).is_none());
    until(|| !statuses.is_busy());
    assert!(statuses.is_known(&at.outside("")));
    assert!(!statuses.is_known(&sub.join("never")));
    statuses.changed(&sub);
    assert!(statuses.is_busy());
    assert_eq!(statuses.git_folder(&sub), Some(at.root().join(".git")));
    // A change below the inner one is the inner one's alone. Both are read out by now.
    let mut seen = 0;
    until(|| {
        std::thread::sleep(Duration::from_millis(400));
        std::mem::replace(&mut seen, woken.load(Ordering::Relaxed)) == woken.load(Ordering::Relaxed)
    });
    let outer = statuses.of(&sub).unwrap();
    fs::write(inner.join("new.txt"), "x").unwrap();
    statuses.changed(&inner.join("new.txt"));
    until(|| statuses.of(&inner).unwrap().counts().paths == 1);
    assert!(Arc::ptr_eq(&outer, &statuses.of(&sub).unwrap()));
    // Many changes at once are all in the last reading.
    for i in 0..20 {
        at.write(&format!("sub/{i}.txt"), "x");
        statuses.changed(&sub);
    }
    at.write("sub/a.txt", "two\n");
    statuses.changed(&sub);
    let changed: PathBuf = sub.join("a.txt");
    until(|| statuses.of(&sub).unwrap().mark(&changed) == Some(Mark::Modified));
    fs::remove_dir_all(at.root().join(".git")).unwrap();
    statuses.changed(at.root());
    until(|| statuses.of(&sub).is_none());
}

/// A letter with a sign over it is one letter to git and may be two to the disk.
#[test]
fn letters_in_pieces_have_marks_too() {
    let at = Fixture::new();
    let name = "u\u{308}ber.txt";
    at.write(name, "x\n");
    let path = at.root().join(name);
    assert_eq!(read_at(&at).mark(&path), Some(Mark::Untracked));
    at.git(&["add", "-A"]);
    assert_eq!(read_at(&at).mark(&path), Some(Mark::Staged));
}

#[test]
fn an_answer_that_came_to_harm_brings_nothing_down() {
    let at = Fixture::new();
    let repository = at.repository();
    let told = b"## main...origin/main [ahead 3, behind 1]\0 M a.txt\0R  new\0old\0?? sub/\0\
                 UU sub/both\0!! target/\0A  sub/inner/x\0";
    maia_testkit::cases(300, |dice| {
        let status = Status::parse(repository.clone(), dice.damaged(told));
        for name in ["a.txt", "sub", "sub/inner", "target/x", "gone", ""] {
            status.mark(&at.root().join(name));
        }
    });
}
