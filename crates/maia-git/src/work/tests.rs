use std::path::MAIN_SEPARATOR;

use super::*;
use crate::act::{Op, run};
use crate::diff::{Direction, LineKind};
use crate::testing::Fixture;

fn read(at: &Fixture) -> Work {
    work(&at.repository()).expect("the changes")
}

type Told = (Change, String, Option<(u32, u32)>);

fn listed(list: &[ChangedFile]) -> Vec<Told> {
    list.iter()
        .map(|f| (f.change, f.shown(), f.lines.map(|l| (l.added, l.removed))))
        .collect()
}

fn diff_of(at: &Fixture, path: &str, list: List) -> WorkDiff {
    let work = read(at);
    let file = work.list(list).iter().find(|f| f.path == Path::new(path));
    let file = file.unwrap_or_else(|| panic!("no {path} in {work:?}"));
    work_diff(&at.repository(), file, list).unwrap()
}

fn numbered(from: u32, to: u32) -> String {
    let lines: Vec<String> = (from..=to).map(|n| format!("line {n}\n")).collect();
    lines.concat()
}

#[test]
fn both_lists_have_their_files_and_counts() {
    let at = Fixture::new();
    at.write("both.txt", numbered(1, 9));
    at.write("gone.txt", "x\n");
    at.write("a name.txt", numbered(20, 40));
    at.commit("mode.sh", "#!/bin/sh\n", "Start");
    let head = at.git(&["rev-parse", "HEAD"]);
    at.write("both.txt", numbered(1, 10));
    at.git(&["add", "both.txt"]);
    at.write("both.txt", numbered(3, 10));
    at.git(&["mv", "a name.txt", "another name.txt"]);
    fs::remove_file(at.root().join("gone.txt")).unwrap();
    at.write("new.txt", "one\ntwo");
    at.write("folder/x.txt", "x\n");
    at.write("data.bin", b"\0\0");
    let work = read(&at);
    assert_eq!(work.head, Some(head));
    assert_eq!(
        listed(&work.staged),
        [
            (Change::Renamed, "another name.txt".into(), Some((0, 0))),
            (Change::Modified, "both.txt".into(), Some((1, 0))),
        ]
    );
    assert_eq!(
        work.staged[0].from.as_deref(),
        Some(Path::new("a name.txt"))
    );
    assert_eq!(
        listed(&work.unstaged),
        [
            (Change::Modified, "both.txt".into(), Some((0, 2))),
            (Change::Deleted, "gone.txt".into(), Some((0, 1))),
            (Change::Untracked, "data.bin".into(), None),
            (Change::Untracked, format!("folder{MAIN_SEPARATOR}"), None),
            (Change::Untracked, "new.txt".into(), Some((2, 0))),
        ]
    );
    assert_eq!(work.summary(), "2 staged \u{b7} 5 not staged");
    let new = diff_of(&at, "new.txt", List::Unstaged).diff;
    assert_eq!((new.lines().len(), new.text(1).as_ref()), (2, "two"));
    let nothing = |path| diff_of(&at, path, List::Unstaged).diff.nothing;
    assert_eq!(nothing("folder/"), Some(Nothing::Folder));
    assert_eq!(nothing("data.bin"), Some(Nothing::Binary));
}

#[test]
fn of_a_link_it_is_said_where_it_leads() {
    let at = Fixture::new();
    if maia_testkit::link("../settings", &at.root().join("link")) {
        let link = diff_of(&at, "link", List::Unstaged).diff;
        assert_eq!(link.text(0).replace('\\', "/"), "../settings");
    }
}

#[test]
fn before_the_first_commit_everything_is_new() {
    let at = Fixture::new();
    assert!(read(&at).is_empty());
    at.write("a.txt", "a\n");
    at.git(&["add", "a.txt"]);
    let work = read(&at);
    assert_eq!(work.head, None);
    assert_eq!(
        listed(&work.staged),
        [(Change::Added, "a.txt".into(), Some((1, 0)))]
    );
    let diff = diff_of(&at, "a.txt", List::Staged).diff;
    assert_eq!(diff.counts(), (1, 0));
    assert!(diff.patch(0, Direction::Unstage).is_some());
    assert!(!diff.splits(0), "a new file goes as a whole");
}

#[test]
fn a_lock_that_a_git_left_behind_is_told_of_and_left_alone() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.write("a.txt", "b\n");
    let path = at.root().join(".git").join("index.lock");
    let lock = fs::File::create(&path).unwrap();
    let stage = || {
        let op = Op::Stage(vec!["a.txt".into()]);
        run(&at.repository(), &op, &[], &|_| Ok(())).unwrap_err()
    };
    // It is there for a moment whenever a git is at work.
    assert_eq!(read(&at).lock, None);
    let said = stage().to_string();
    assert!(said.starts_with("Another git is at work"), "{said}");
    let hours = std::time::Duration::from_hours(3);
    lock.set_modified(std::time::SystemTime::now() - hours)
        .unwrap();
    let known = read(&at).lock.expect("it is told of");
    assert_eq!(known.path(), path);
    let said = stage().to_string();
    assert!(said.contains("index.lock is from 3 hours ago"), "{said}");
    assert!(path.exists());
    fs::remove_file(&path).unwrap();
    assert_eq!(read(&at).lock, None);
}

#[test]
fn a_file_in_conflict_shows_its_two_sides() {
    let at = Fixture::new();
    at.commit("a.txt", "base\n", "Start");
    at.git(&["checkout", "-qb", "topic"]);
    at.commit("a.txt", "theirs\n", "Theirs");
    at.git(&["checkout", "-q", "main"]);
    at.commit("a.txt", "ours\n", "Ours");
    at.git_fails(&["merge", "-q", "topic"]);
    let work = read(&at);
    assert_eq!(work.doing, Some(Doing::Merge));
    assert_eq!(work.unstaged[0].change, Change::Conflict);
    let shown = diff_of(&at, "a.txt", List::Unstaged);
    assert_eq!(shown.conflicts.len(), 1);
    assert_eq!(shown.conflicts[0].their_lines, ["theirs"]);
    assert_eq!(shown.diff.nothing, None);
    at.write("a.txt", "both\n");
    let shown = diff_of(&at, "a.txt", List::Unstaged);
    assert_eq!(shown.diff.nothing, Some(Nothing::Settled));
}

#[test]
#[cfg(target_os = "linux")]
fn names_that_are_not_text_can_be_staged() {
    let at = Fixture::new();
    let name = maia_base::names::from_bytes(b"caf\xe9 *.txt".to_vec());
    fs::write(at.root().join(&name), "x\n").unwrap();
    let work = read(&at);
    let op = Op::Stage(vec![work.unstaged[0].path.clone()]);
    run(&at.repository(), &op, &[], &|_| Ok(())).unwrap();
    assert_eq!(read(&at).staged[0].path, Path::new(&name));
}

/// What the index has of a file.
fn indexed(at: &Fixture, path: &str) -> Vec<u8> {
    let name = format!(":{path}");
    let tool = at.tools().tool("git").unwrap().within(at.root());
    tool.args(["cat-file", "blob", &name]).run().unwrap().out
}

/// What the index has after some lines were staged: those of its own that were not picked,
/// and the picked new ones.
fn expected(diff: &Diff, old: &[u8], picked: &[usize]) -> Vec<u8> {
    let old: Vec<&[u8]> = old.split_inclusive(|&b| b == b'\n').collect();
    let mut all: Vec<Vec<u8>> = Vec::new();
    let mut at = 0;
    for (n, line) in diff.lines().iter().enumerate() {
        let is_picked = picked.contains(&n);
        if line.old > 0 {
            // Everything between hunks.
            while at + 1 < line.old as usize {
                all.push(old[at].to_vec());
                at += 1;
            }
            if line.kind == LineKind::Same || !is_picked {
                all.push(old[at].to_vec());
            }
            at += 1;
        } else if is_picked {
            let text = diff.text(n).replace('\u{240d}', "\r");
            all.push([text.as_bytes(), b"\n"].concat());
        }
    }
    all.extend(old[at..].iter().map(|line| line.to_vec()));
    // Where a line break is missing in the middle it had to be added.
    let last = all.len().saturating_sub(1);
    for line in &mut all[..last] {
        if line.last() != Some(&b'\n') {
            line.push(b'\n');
        }
    }
    all.concat()
}

/// How the lines of a file end, in the work tree and in the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    Plain,
    /// `\r\n` in the files alone: what git for Windows sets for everybody.
    ConvertedByGit,
    /// `\r\n` in some lines, which git takes as they are.
    Mixed,
}

#[test]
fn any_lines_go_in_and_come_out_again() {
    lines_go_in_and_out(Ends::Plain);
}

#[test]
fn lines_that_end_as_on_windows_go_in_byte_for_byte() {
    lines_go_in_and_out(Ends::ConvertedByGit);
    lines_go_in_and_out(Ends::Mixed);
}

fn lines_go_in_and_out(ends: Ends) {
    let at = Fixture::new();
    let converts = (ends == Ends::ConvertedByGit).to_string();
    at.git(&["config", "core.autocrlf", &converts]);
    let mut seed = 11_u64;
    let mut next = move |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };
    let trash = |_: &Path| Ok(());
    for round in 0..15 {
        let end = |text: String, coin: usize| match ends {
            Ends::Mixed if coin == 0 => text + "\r",
            _ => text,
        };
        let old: Vec<String> = (0..12).map(|n| end(format!("line {n}"), next(2))).collect();
        let mut new = old.clone();
        for change in 0..=next(6) {
            let place = next(new.len());
            match next(3) {
                0 => drop(new.remove(place)),
                1 => new[place] = end(format!("changed {change}"), next(2)),
                _ => new.insert(place, end(format!("added {change}"), next(2))),
            }
        }
        let end =
            |lines: Vec<String>, ended: bool| lines.join("\n") + if ended { "\n" } else { "" };
        let old = end(old, next(2) == 0);
        let new = end(new, next(2) == 0);
        at.commit("a.txt", &format!("{old}{round}"), "Other");
        at.commit("a.txt", &old, "Old");
        // The person's own tools write them so.
        let written = match ends {
            Ends::ConvertedByGit => new.replace('\n', "\r\n"),
            Ends::Plain | Ends::Mixed => new.clone(),
        };
        at.write("a.txt", &written);
        if old == new {
            continue;
        }
        let diff = diff_of(&at, "a.txt", List::Unstaged).diff;
        assert!(diff.splits(0));
        let changes = diff.lines().iter().enumerate();
        let changes = changes.filter(|(_, line)| line.kind != LineKind::Same);
        let picked: Vec<usize> = changes.map(|(n, _)| n).filter(|_| next(2) == 0).collect();
        let mut staged = 0;
        // From the last hunk on, so that the numbers of the others stay right.
        for hunk in (0..diff.hunks().len()).rev() {
            if let Some(patch) = diff.patch_of_lines(hunk, &picked, Direction::Stage) {
                let said = run(&at.repository(), &Op::Part(patch), &[], &trash);
                assert!(said.unwrap().starts_with("Staged "));
                staged += 1;
            }
        }
        assert_eq!(staged > 0, !picked.is_empty());
        let now = indexed(&at, "a.txt");
        let wanted = expected(&diff, old.as_bytes(), &picked);
        assert_eq!(
            String::from_utf8_lossy(&now).trim_end(),
            String::from_utf8_lossy(&wanted).trim_end(),
            "{ends:?}, round {round}: {picked:?} of {diff:?}"
        );
        assert_eq!(at.text("a.txt"), written, "the file itself stays");
        // Out again, a line at a time: the index is as it was.
        for _ in 0..100 {
            let work = read(&at);
            let Some(file) = work.staged.first() else {
                break;
            };
            let diff = work_diff(&at.repository(), file, List::Staged)
                .unwrap()
                .diff;
            let changes = diff.lines().iter().enumerate();
            let changes: Vec<usize> = changes
                .filter(|(_, line)| line.kind != LineKind::Same)
                .map(|(n, _)| n)
                .collect();
            let one = changes[next(changes.len())];
            let hunk = diff
                .hunks()
                .iter()
                .position(|hunk| hunk.lines.contains(&one));
            let patch = diff.patch_of_lines(hunk.unwrap(), &[one], Direction::Unstage);
            let said = run(&at.repository(), &Op::Part(patch.unwrap()), &[], &trash).unwrap();
            assert_eq!(said, "Unstaged 1 line");
        }
        assert_eq!(read(&at).staged, []);
        assert_eq!(indexed(&at, "a.txt"), old.as_bytes());
    }
}

/// Every file of Windows is written so, and only a change of it is worth a sign.
#[test]
fn a_new_file_says_nothing_of_line_ends_that_git_converts() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.git(&["config", "core.autocrlf", "true"]);
    at.write("new.txt", "one\r\ntwo\r\n");
    let diff = diff_of(&at, "new.txt", List::Unstaged).diff;
    assert_eq!((diff.text(0).as_ref(), diff.counts()), ("one", (2, 0)));
    at.git(&["config", "core.autocrlf", "false"]);
    for (attributes, shown) in [
        ("", "one\u{240d}"),
        ("* text=auto", "one"),
        ("*.txt eol=crlf", "one"),
        ("*.txt -text", "one\u{240d}"),
    ] {
        at.write(".gitattributes", attributes);
        let diff = diff_of(&at, "new.txt", List::Unstaged).diff;
        assert_eq!(diff.text(0), shown, "{attributes}");
    }
    // What a person keeps as it is stays so where all else is converted.
    at.git(&["config", "core.autocrlf", "true"]);
    let diff = diff_of(&at, "new.txt", List::Unstaged).diff;
    assert_eq!(diff.text(0), "one\u{240d}");
}

#[test]
fn an_answer_that_came_to_harm_brings_nothing_down() {
    let told = b"# branch.oid 0123\0# branch.head main\x001 MM N... 100644 100644 100644 1 2 a b\0\
                 2 R. N... 100644 100644 100644 1 2 R100 new\0old\0? fresh\0\
                 u UU N... 100644 100644 100644 100644 1 2 3 both\0";
    maia_testkit::cases(300, |dice| {
        let work = Work::parse(&dice.damaged(told));
        assert!(work.in_conflict() <= work.unstaged.len());
        work.summary();
    });
}
