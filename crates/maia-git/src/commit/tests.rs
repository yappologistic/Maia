use std::path::PathBuf;

use maia_base::Wake;

use super::*;
use crate::changed::Lines;
use crate::history::{Listing, Log, Subject};
use crate::testing::Fixture;

/// The newest commit of the history, as a list hands it over.
fn newest(at: &Fixture) -> Between {
    let listing = Listing {
        of: Subject::Everything,
        query: None,
        cache: None,
    };
    let mut log = Log::open(&at.repository(), listing, &Wake::none());
    while log.is_empty() {
        log.poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Between::commit(log.get(0).unwrap())
}

fn file_of<'a>(details: &'a Details, path: &str) -> &'a ChangedFile {
    let found = details
        .files
        .iter()
        .find(|file| file.path == Path::new(path));
    found.unwrap_or_else(|| panic!("no {path} in {:?}", details.files))
}

#[test]
fn a_commit_lists_its_files_and_counts() {
    let at = Fixture::new();
    let text = "one\ntwo\nthree\nfour\nfive\n";
    at.write("old name.txt", text);
    at.write("gone.txt", "x\n");
    at.write("dir/a.txt", "a\nb\n");
    at.commit("pic.png", "\u{89}PNG\0old", "Start");
    let first = newest(&at);
    let details = details_of(&at, &first);
    assert_eq!(details.files.len(), 4, "a first commit adds everything");
    assert!(
        details
            .files
            .iter()
            .all(|file| file.change == Change::Added)
    );
    // One of the names that git would write with quotes and numbers.
    let odd = if cfg!(windows) {
        "new n\u{e4}me.txt"
    } else {
        "new\tname.txt"
    };
    at.git(&["mv", "old name.txt", odd]);
    at.git(&["rm", "-q", "gone.txt"]);
    at.write(odd, format!("{text}six\n"));
    at.write("dir/a.txt", "a\nB\nc\n");
    at.commit(
        "pic.png",
        "\u{89}PNG\0new",
        "Change\n\nWhy it was done.\n\nAnd more.",
    );
    let commit = newest(&at);
    let details = details_of(&at, &commit);
    assert_eq!(details.body, "Why it was done.\n\nAnd more.");
    assert_eq!(details.summary(), "4 files changed");
    assert_eq!((details.added, details.removed), (3, 2));
    let renamed = file_of(&details, odd);
    assert_eq!(renamed.change, Change::Renamed);
    assert_eq!(renamed.from, Some(PathBuf::from("old name.txt")));
    assert_eq!(
        file_of(&details, "dir/a.txt").lines,
        Some(Lines {
            added: 2,
            removed: 1
        })
    );
    assert_eq!(file_of(&details, "pic.png").lines, None);
    let repository = at.repository();
    let diff = file_diff(&repository, &commit, renamed).unwrap();
    assert_eq!(diff.counts(), (1, 0));
    assert!(
        diff.patch(0, diff::Direction::Stage).is_none(),
        "for looking"
    );
    let old = picture(
        &repository,
        &commit,
        file_of(&details, "pic.png"),
        Version::Old,
    );
    assert_eq!(old.unwrap().unwrap(), "\u{89}PNG\0old".as_bytes());
    // The file as of the commit; a deleted one as it was before.
    let text_of = |path: &str| match contents(&repository, &commit, file_of(&details, path)) {
        Ok(Contents::Text(text)) => (0..text.len()).map(|n| text.line(n).to_owned()).collect(),
        other => vec![format!("{other:?}")],
    };
    assert_eq!(text_of("dir/a.txt"), ["a", "B", "c"]);
    assert_eq!(text_of("gone.txt"), ["x"]);
    assert_eq!(text_of(odd).len(), 6);
    let shown = contents(&repository, &commit, file_of(&details, "pic.png")).unwrap();
    assert!(matches!(shown, Contents::Picture(_)));
}

fn details_of(at: &Fixture, commit: &Between) -> Details {
    details(&at.repository(), commit).unwrap()
}

#[test]
fn a_merge_shows_what_it_brought_in() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.git(&["checkout", "-qb", "topic"]);
    at.commit("b.txt", "b\n", "On topic");
    at.git(&["checkout", "-q", "main"]);
    at.commit("c.txt", "c\n", "On main");
    at.git(&["merge", "-q", "--no-ff", "-m", "Together", "topic"]);
    let details = details_of(&at, &newest(&at));
    assert_eq!(details.files.len(), 1);
    assert_eq!(details.files[0].shown(), "b.txt");
}

#[test]
fn large_and_odd_files_are_shown_as_far_as_they_can_be() {
    let at = Fixture::new();
    at.write("big.txt", "a line of text\n".repeat(100_000));
    at.write("data.bin", b"\0\x01\x02");
    at.write("empty.txt", "");
    let is_linked = maia_testkit::link("big.txt", &at.root().join("link"));
    at.commit("latin.txt", "x\n", "Start");
    std::fs::write(at.root().join("latin.txt"), b"caf\xe9\tx\r\n").unwrap();
    at.git(&["commit", "-q", "--amend", "-am", "Start"]);
    let commit = newest(&at);
    let details = details_of(&at, &commit);
    let repository = at.repository();
    let diff = |path: &str| file_diff(&repository, &commit, file_of(&details, path)).unwrap();
    let big = diff("big.txt");
    assert!(big.is_cut && big.lines().len() > 50_000);
    assert_eq!(diff("data.bin").nothing, Some(Nothing::Binary));
    assert_eq!(diff("empty.txt").nothing, Some(Nothing::NoTextChanged));
    if is_linked {
        assert_eq!(diff("link").text(0), "big.txt");
    }
    let contents = |path: &str| contents(&repository, &commit, file_of(&details, path)).unwrap();
    assert!(matches!(contents("big.txt"), Contents::Text(text) if text.is_cut));
    assert!(matches!(
        contents("data.bin"),
        Contents::Nothing(Nothing::Binary)
    ));
    let Contents::Text(latin) = contents("latin.txt") else {
        panic!("text it is");
    };
    assert_eq!(latin.line(0), "caf\u{fffd}    x");
    assert!(Text::of(b"", false).is_empty());
}

#[test]
fn only_names_of_commits_are_taken() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    for name in ["--output=x", "HEAD", "", "abc"] {
        let odd = Between::two(name, name);
        assert!(details(&at.repository(), &odd).is_err(), "{name}");
    }
}
