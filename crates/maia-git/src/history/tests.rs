use std::fmt::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use super::*;
use crate::paths;
use crate::testing::Fixture;

fn everything() -> Listing {
    Listing {
        of: Subject::Everything,
        query: None,
        cache: None,
    }
}

fn wait(log: &mut Log, mut enough: impl FnMut(&Log) -> bool) {
    let begun = Instant::now();
    while !enough(log) {
        assert!(begun.elapsed() < Duration::from_secs(30), "it never came");
        log.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn read(at: &Fixture, listing: Listing) -> Log {
    let mut log = Log::open(&at.repository(), listing, &Wake::none());
    wait(&mut log, |log| {
        log.want(log.len());
        log.is_complete()
    });
    log
}

fn subjects(log: &Log) -> Vec<&str> {
    (0..log.len())
        .filter_map(|at| log.get(at))
        .map(Commit::subject)
        .collect()
}

/// `count` commits on one line, each with a file of its own number.
pub(super) fn many(count: usize) -> String {
    let mut stream = String::new();
    for n in 1..=count {
        let subject = format!("Commit {n}");
        let _ = write!(
            stream,
            "commit refs/heads/main\nmark :{n}\n\
             committer Ada Lovelace <ada@example.com> {} +0000\ndata {}\n{subject}\n",
            1_700_000_000 + n * 60,
            subject.len()
        );
        if n > 1 {
            let _ = writeln!(stream, "from :{}", n - 1);
        }
        let text = format!("{n}\n");
        let _ = writeln!(
            stream,
            "M 644 inline f{}\ndata {}\n{text}",
            n % 10,
            text.len()
        );
    }
    stream
}

#[test]
fn a_commit_says_everything_a_row_shows() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "a\n", "Start");
    at.git(&["tag", "v1"]);
    at.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    at.git(&["update-ref", "refs/remotes/origin/other", "HEAD"]);
    at.git(&["branch", "topic"]);
    let log = read(&at, everything());
    let commit = log.get(0).unwrap();
    assert_eq!(commit.hash(), first);
    assert_eq!(commit.parents().count(), 0);
    assert_eq!(
        (commit.author(), commit.email(), commit.subject()),
        ("Ada Lovelace", "ada@example.com", "Start")
    );
    assert!((commit.time() - maia_base::time::now()).abs() < 100);
    let mut labels: Vec<(RefKind, &str, Vec<&str>)> = commit
        .labels()
        .into_iter()
        .map(|label| (label.at.kind, label.at.name, label.on_remotes))
        .collect();
    assert_eq!(labels.remove(0), (RefKind::Head, "main", vec!["origin"]));
    labels.sort_unstable_by_key(|label| label.1);
    assert_eq!(
        labels,
        [
            (RefKind::Remote, "origin/other", vec![]),
            (RefKind::Branch, "topic", vec![]),
            (RefKind::Tag, "v1", vec![]),
        ]
    );
    at.git(&["checkout", "-q", "--detach"]);
    let log = read(&at, everything());
    let head = log.get(0).unwrap().refs().next().unwrap();
    assert_eq!((head.kind, head.name), (RefKind::Head, "HEAD"));
}

#[test]
fn merges_are_drawn_as_a_graph() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.git(&["checkout", "-qb", "topic"]);
    at.commit("b.txt", "b\n", "On topic");
    at.git(&["checkout", "-q", "main"]);
    at.commit("c.txt", "c\n", "On main");
    at.git(&["merge", "-q", "--no-ff", "-m", "Together", "topic"]);
    let log = read(&at, everything());
    assert!(log.is_graph() && log.get(0).unwrap().is_merge());
    assert_eq!(subjects(&log)[0], "Together");
    let rows: Vec<Row> = (0..4).map(|at| log.row(at)).collect();
    assert_eq!(rows[0].leaving.iter().collect::<Vec<_>>(), [0, 1]);
    assert_eq!(rows[3].joining.iter().collect::<Vec<_>>(), [1]);
    assert!(rows[3].leaving.is_empty());
}

#[test]
fn only_what_is_looked_at_is_read() {
    let at = Fixture::new();
    at.import(many(2000));
    let mut log = Log::open(&at.repository(), everything(), &Wake::none());
    wait(&mut log, |log| log.len() >= page::PAGE);
    std::thread::sleep(Duration::from_millis(50));
    log.poll();
    assert_eq!(log.len(), page::PAGE, "no more than the first page");
    assert!(!log.is_complete());
    log.want(700);
    wait(&mut log, |log| log.len() > 700);
    assert!(log.len() < 1000);
    assert_eq!(log.get(700).unwrap().subject(), "Commit 1300");
    // A commit far down is found by reading on.
    let hash = at.git(&["rev-parse", "main~1500"]);
    assert_eq!(log.find(&hash), Found::NotYet);
    wait(&mut log, |log| log.find(&hash) == Found::At(1500));
    assert_eq!(log.find("0123"), Found::NotYet);
    wait(&mut log, |log| log.find("0123") == Found::Nowhere);
    assert_eq!(log.len(), 2000);
    assert!(log.get(2000).is_none());
}

#[test]
fn a_list_that_is_dropped_ends_its_git() {
    let at = Fixture::new();
    at.import(many(3));
    // This one never answers a question about commits.
    let real = at.tools().find("git").unwrap();
    let life = at.outside("life");
    let slow = Fixture::new();
    slow.program(
        "git",
        &format!(
            "case \"$*\" in *' log '*) while echo >> '{}'; do sleep 0.05; done;; esac\n\
             exec '{}' \"$@\"",
            paths::text(&life),
            paths::text(&real)
        ),
    );
    let repository = Repository::around(at.root(), &slow.tools()).unwrap();
    let log = Log::open(&repository, everything(), &Wake::none());
    let begun = Instant::now();
    let lived = || std::fs::metadata(&life).map_or(0, |about| about.len());
    let wait = |is: &dyn Fn() -> bool| {
        while !is() {
            assert!(begun.elapsed() < Duration::from_secs(30), "{}", lived());
        }
    };
    let goes_on = |during: u64| {
        let before = lived();
        std::thread::sleep(Duration::from_millis(during));
        lived() > before
    };
    wait(&|| goes_on(20));
    drop(log);
    wait(&|| !goes_on(500));
}

#[test]
fn a_repository_without_commits_has_an_empty_history() {
    let at = Fixture::new();
    let log = read(&at, everything());
    assert_eq!((log.len(), log.trouble()), (0, None));
    // A new branch without a commit of its own still shows the others.
    at.commit("a.txt", "a\n", "Start");
    at.git(&["checkout", "-q", "--orphan", "fresh"]);
    assert_eq!(subjects(&read(&at, everything())), ["Start"]);
}

#[test]
fn trouble_is_said_plainly() {
    let at = Fixture::new();
    let hash = at.commit("a.txt", "a\n", "Start");
    at.commit("a.txt", "b\n", "Next");
    let (folder, file) = hash.split_at(2);
    std::fs::remove_file(at.root().join(".git/objects").join(folder).join(file)).unwrap();
    let log = read(&at, everything());
    let trouble = log.trouble().expect("a trouble");
    assert!(
        trouble.contains(&hash) && !trouble.contains("fatal:"),
        "{trouble}"
    );
}

#[test]
fn a_file_is_followed_through_its_renames() {
    let at = Fixture::new();
    let text = "one\ntwo\nthree\nfour\nfive\nsix\n";
    at.commit("old.txt", text, "Written");
    at.commit("other.txt", "x\n", "Something else");
    at.git(&["mv", "old.txt", "new.txt"]);
    at.git(&["commit", "-qm", "Renamed"]);
    at.commit("new.txt", &format!("{text}seven\n"), "Longer");
    let listing = |query: Option<&str>| Listing {
        of: Subject::File("new.txt".into()),
        query: query.map(|q| Query::parse(q, 0)),
        cache: None,
    };
    let log = read(&at, listing(None));
    assert_eq!(subjects(&log), ["Longer", "Renamed", "Written"]);
    assert!(!log.is_graph());
    assert!(!log.row(0).from_above && log.row(1).from_above);
    assert!(!log.row(1).leaving.is_empty() && log.row(2).leaving.is_empty());
    assert_eq!(subjects(&read(&at, listing(Some("rename")))), ["Renamed"]);
}

#[test]
fn a_search_narrows_by_all_of_its_words() {
    let at = Fixture::new();
    at.commit("src/a.rs", "a\n", "Add the loom");
    at.commit(
        "docs/a.md",
        "a\n",
        "Describe the loom\n\nIt weaves patterns.",
    );
    let env = [
        "-c",
        "user.name=Grace Hopper",
        "-c",
        "user.email=grace@example.com",
    ];
    at.write("src/b.rs", "b\n");
    at.git(&["add", "-A"]);
    at.git(&[&env[..], &["commit", "-qm", "Fix a moth"]].concat());
    let hash = at.git(&["rev-parse", "HEAD"]);
    let search = |typed: &str| {
        let listing = Listing {
            query: Some(Query::parse(typed, maia_base::time::now())),
            ..everything()
        };
        subjects(&read(&at, listing)).join(", ")
    };
    assert_eq!(search("loom"), "Describe the loom, Add the loom");
    assert_eq!(search("weaves"), "Describe the loom");
    assert_eq!(search("author:grace"), "Fix a moth");
    assert_eq!(search("author:Grace path:src"), "Fix a moth");
    assert_eq!(search("author:Grace path:docs"), "");
    assert_eq!(
        search("path:docs author:ada author:grace"),
        "Describe the loom"
    );
    assert_eq!(search(hash.get(..7).unwrap()), "Fix a moth");
    assert_eq!(search("since:1h loom path:src"), "Add the loom");
    assert_eq!(search("until:yesterday"), "");
}

#[test]
fn a_long_history_opens_by_the_kept_graph_the_next_time() {
    use shortcut::Shortcut;
    let at = Fixture::new();
    at.import(many(50));
    let cache = at.outside("cache");
    let repository = at.repository();
    let git = Git::open(&repository).unwrap();
    let shortcut = Shortcut::of(&repository, Some(&cache));
    let graphs = || {
        let found = std::fs::read_dir(cache.join("graphs"))
            .into_iter()
            .flatten();
        found
            .flatten()
            .filter(|f| f.path().join("info/commit-graph").exists())
            .count()
    };
    shortcut.leave_behind(&git, Duration::from_millis(1));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(graphs(), 0, "nothing to gain");
    shortcut.leave_behind(&git, Duration::from_secs(5));
    let begun = Instant::now();
    while graphs() == 0 {
        assert!(
            begun.elapsed() < Duration::from_secs(20),
            "none was written"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    // It is gone by, and commits made since are there as well.
    let trace = at.git(&["rev-parse", "HEAD"]);
    at.git(&["reset", "-q", "--hard"]);
    at.commit("new.txt", "x\n", "Later");
    let listing = Listing {
        cache: Some(cache.clone()),
        ..everything()
    };
    let log = read(&at, listing);
    assert_eq!((log.len(), log.trouble()), (51, None));
    assert_eq!(log.get(1).unwrap().hash(), trace);
    assert!(!at.root().join(".git/objects/info/commit-graph").exists());
    // One of its own is better.
    at.git(&["commit-graph", "write", "--reachable"]);
    std::fs::remove_dir_all(&cache).unwrap();
    Shortcut::of(&repository, Some(&cache)).leave_behind(&git, Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(graphs(), 0);
}

fn settle(browser: &mut Browser, done: impl Fn(&mut Browser) -> bool) {
    let begun = Instant::now();
    loop {
        browser.poll();
        if done(browser) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(30), "it never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn lists_come_back_as_they_were_left() {
    let at = Fixture::new();
    at.import(many(600));
    let mut browser = Browser::open(&at.repository(), None, &Wake::none());
    browser.log().want(299);
    settle(&mut browser, |b| b.log().len() >= 300);
    let read = browser.log().len();
    browser.search("commit 5");
    browser.search("commit 59");
    assert_eq!(
        browser.log().len(),
        read,
        "the list stays until something is found"
    );
    settle(&mut browser, |b| b.query().is_some());
    settle(&mut browser, |b| b.log().is_complete());
    assert_eq!(browser.log().len(), 16, "59 to 559, and 590 to 599");
    browser.search(" ");
    assert_eq!((browser.query(), browser.log().len()), (None, read));
    browser.show_file(Path::new("f3"));
    settle(&mut browser, |b| b.log().is_complete());
    assert_eq!(
        (browser.file(), browser.log().len()),
        (Some(Path::new("f3")), 60)
    );
    // One that the file's list has is found there, another in the whole history.
    let inside = browser.log().get(5).unwrap().hash().to_owned();
    browser.seek(&inside);
    assert_eq!(browser.sought(), Some(Found::At(5)));
    assert_eq!(browser.sought(), None);
    let other = at.git(&["rev-parse", "main~590"]);
    browser.seek(&other);
    assert_eq!(browser.file(), None);
    settle(&mut browser, |b| b.sought() == Some(Found::At(590)));
    browser.show_file(Path::new("f3"));
    settle(&mut browser, |b| b.log().is_complete());
    at.git(&["reset", "-q", "--hard"]);
    at.commit("f3", "new\n", "Newest");
    let before = tips(&at.repository()).unwrap();
    assert_eq!(tips(&at.repository()).unwrap(), before);
    at.commit("f3", "newer\n", "Newest");
    assert_ne!(
        tips(&at.repository()).unwrap(),
        before,
        "a branch has moved"
    );
    browser.reload(1);
    assert!(
        !browser.log().is_empty(),
        "the list went before the new one came"
    );
    settle(&mut browser, |b| !b.is_reloading() && b.log().is_complete());
    assert_eq!(browser.log().get(0).unwrap().subject(), "Newest");
    browser.show_everything();
    settle(&mut browser, |b| !b.log().is_empty());
    assert_eq!(browser.log().get(0).unwrap().subject(), "Newest");
}

#[test]
fn a_list_that_is_read_again_goes_as_far_as_the_one_before() {
    let at = Fixture::new();
    at.import(many(600));
    let mut browser = Browser::open(&at.repository(), None, &Wake::none());
    browser.reload(400);
    settle(&mut browser, |b| !b.is_reloading());
    assert!(browser.log().len() >= 400, "{}", browser.log().len());
    // There are not that many.
    browser.reload(4_000);
    settle(&mut browser, |b| !b.is_reloading());
    assert_eq!(browser.log().len(), 600);
}
