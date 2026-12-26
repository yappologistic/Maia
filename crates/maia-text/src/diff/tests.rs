use std::path::Path;

use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::*;
use crate::testing::Folder;

#[test]
fn lines_know_their_kind_and_number() {
    let diff = Diff::read(
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -10,3 +20,2 @@ fn f\n same\n--- old\n-old\n+++ new\n\
         \\ No newline at end of file\n-- \n2.4\n@@ -1 +1 @@\n-a\n+b\n",
    );
    let kinds: Vec<_> = (0..14).map(|line| diff.kind(line)).collect();
    let (head, hunk) = (Kind::Head, Kind::Hunk);
    let (same, removed, added) = (Kind::Same, Kind::Removed, Kind::Added);
    let expected = [
        head,
        head,
        head,
        hunk,
        same,
        removed,
        removed,
        added,
        Kind::Remark,
        head,
        head,
        hunk,
        removed,
        added,
    ];
    assert_eq!(kinds, expected);
    assert_eq!(diff.numbers(4), (Some(10), Some(20)));
    assert_eq!(diff.numbers(6), (Some(12), None));
    assert_eq!(diff.numbers(7), (None, Some(21)));
    assert_eq!(
        (diff.numbers(3), diff.numbers(99)),
        ((None, None), (None, None))
    );
    assert_eq!((diff.counts(), diff.note()), ((2, 3), None));
}

#[test]
fn a_hunk_shorter_than_it_says_ends() {
    let diff =
        Diff::read("@@ -1,99 +1,99 @@\n a\n\n+b\ndiff --git a/y b/y\n@@ -0,0 +1 @@\n+c\n@@ -x\n");
    let kinds: Vec<_> = (0..8).map(|line| diff.kind(line)).collect();
    let (head, hunk, same, added) = (Kind::Head, Kind::Hunk, Kind::Same, Kind::Added);
    assert_eq!(kinds, [hunk, same, same, added, head, hunk, added, head]);
    let last = Diff::read("@@ -4294967295,2 +0,4294967295 @@\n a\n b\n");
    assert_eq!(last.numbers(2).1, Some(1), "no overflow");
}

#[test]
fn sides_put_a_change_beside_what_it_replaced() {
    let diff = Diff::read(
        "@@ -10,5 +10,5 @@ fn f\n same\n-old a\n-old b\n+new a\n tail\n+added\n-last\n\
         \\ No newline at end of file\n+last\n",
    );
    let both = |line| Row::Lines(Some(line), Some(line));
    let expected = [
        Row::Heading(0),
        both(1),
        Row::Lines(Some(2), Some(4)),
        Row::Lines(Some(3), None),
        both(5),
        // What is removed after an addition is another change.
        Row::Lines(None, Some(6)),
        Row::Lines(Some(7), Some(9)),
    ];
    assert_eq!(diff.sides(), expected);
}

#[test]
fn a_patch_is_told_by_its_name() {
    assert!(is_diff("fix.patch") && is_diff("a.b.DIFF") && !is_diff(".diff") && !is_diff("diff"));
}

/// With the real git, where there is one.
#[test]
fn two_files_are_compared() {
    let tools = Tools::system();
    if !tools.have("git") {
        return;
    }
    let folder = Folder::new("diff");
    let compare = |old: &Path, new: &Path| compare(old, new, &tools, &Cancel::new());
    let old = folder.file("-old é.txt", "one\n--- two\nthree\n");
    let new = folder.file("new.txt", "one\nthree\r\nfour\n");
    let diff = compare(&old, &new).unwrap();
    assert_eq!(diff.kind(0), Kind::Hunk);
    assert_eq!(diff.counts(), (2, 2));
    let text = diff.text().text();
    assert!(
        text.contains("\n---- two\n") && text.contains("\n+three␍\n"),
        "{text}"
    );
    assert!(compare(&old, &old).unwrap().is_empty());

    let link = folder.at("link");
    std::os::unix::fs::symlink(&new, &link).unwrap();
    assert!(
        compare(&link, &new).unwrap().is_empty(),
        "a link is what it leads to"
    );
    let picture = folder.file("a.png", b"\x89PNG\0\0");
    assert!(matches!(compare(&old, &picture), Err(Refused::Binary)));
    assert!(matches!(
        compare(&old, folder.path()),
        Err(Refused::Unreadable)
    ));
    let pipe = folder.at("pipe");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RWXU).unwrap();
    assert!(matches!(compare(&old, &pipe), Err(Refused::Unreadable)));
    let empty = folder.file("empty", "");
    let long = folder.file("long.txt", "line\n".repeat(200_000));
    let diff = compare(&empty, &long).unwrap();
    assert_eq!(diff.counts().0, MOST_LINES - 1);
    assert_eq!(
        diff.note().as_deref(),
        Some("The diff goes on past 50,000 lines")
    );

    let cancel = Cancel::new();
    cancel.cancel();
    let cancelled = super::compare(&empty, &long, &tools, &cancel);
    assert!(matches!(cancelled, Err(Refused::Cancelled)));
    let none = super::compare(&old, &new, &Tools::stand_ins(folder.path()), &Cancel::new());
    assert!(matches!(none, Err(Refused::NoGit)));
}

/// A carriage return is no line of its own here, or all after it would be off by one.
#[test]
fn carriage_returns_are_shown() {
    let diff = Diff::read("@@ -1,2 +1,2 @@\r\n a\r\n-b\rc\n+b\r\n");
    assert_eq!(
        diff.text().text(),
        "@@ -1,2 +1,2 @@\n a\n-b\u{240d}c\n+b\u{240d}\n"
    );
    assert_eq!((diff.text().len(), diff.kind(3)), (4, Kind::Added));
}

#[test]
fn titles_tell_two_files_apart() {
    let title = |old: &str, new: &str| title(Path::new(old), Path::new(new));
    assert_eq!(title("/a/x.rs", "/b/y.rs"), "x.rs → y.rs");
    assert_eq!(title("/a/x.rs", "/b/x.rs"), "a/x.rs → b/x.rs");
    assert_eq!(title("/x.rs", "/b/x.rs"), "/x.rs → b/x.rs");
}
