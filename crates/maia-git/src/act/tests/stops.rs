//! What can stop at a conflict, and going on from there.

use super::*;

/// `main` and `topic` that changed the same line, and each a file of its own.
fn apart() -> Fixture {
    let at = Fixture::new();
    at.commit("a.txt", "base\n", "Start");
    at.git(&["checkout", "-qb", "topic"]);
    at.commit("topic.txt", "t\n", "Only on topic");
    at.commit("a.txt", "theirs\n", "Theirs");
    at.git(&["checkout", "-q", "main"]);
    at.commit("a.txt", "ours\n", "Ours");
    at
}

fn is_conflict(result: &Result<String, Refused>) -> bool {
    matches!(result, Err(Refused::Conflicts))
}

/// Settles the first conflict of the first file that has one.
fn settle(at: &Fixture, side: Side) -> Op {
    let file = read(at).unstaged.remove(0);
    let shown = work_diff(&at.repository(), &file, List::Unstaged).unwrap();
    Op::Settle {
        path: file.path,
        at: 0,
        seen: shown.conflicts[0].clone(),
        side,
    }
}

#[test]
fn a_merge_goes_through_its_conflicts() {
    let at = apart();
    let merge = Op::Merge("topic".into());
    let result = try_op(&at, &merge);
    assert!(is_conflict(&result) && merge.moved(&result));
    assert_eq!(read(&at).doing, Some(Doing::Merge));
    // Staging it as it is would commit the markers.
    for op in [Op::Stage(paths(&["a.txt"])), Op::StageAll] {
        let said = refuses(&at, &op);
        assert_eq!(said, "a.txt still has conflict markers: settle them first.");
    }
    assert_eq!(
        refuses(&at, &Op::Continue),
        "Some files are still in conflict."
    );
    assert_eq!(refuses(&at, &Op::Skip), "A merge has no commit to skip.");
    let both = settle(&at, Side::Both);
    assert_eq!(does(&at, &both), "Resolved a.txt");
    assert_eq!(at.text("a.txt"), "ours\ntheirs\n");
    assert_eq!(refuses(&at, &both), "That file isn't in conflict any more");
    // Taking everything out of the index doesn't forget that this is a merge.
    does(&at, &Op::UnstageAll);
    assert_eq!(read(&at).doing, Some(Doing::Merge));
    does(&at, &Op::StageAll);
    assert_eq!(does(&at, &Op::Continue), "Finished the merge");
    assert_eq!(
        at.git(&["log", "-1", "--format=%B"]),
        "Merge branch 'topic'"
    );
    assert_eq!(at.git(&["rev-list", "--count", "--merges", "HEAD"]), "1");
    assert_eq!(does(&at, &merge), "main already has everything on topic");
}

#[test]
fn giving_up_goes_back() {
    let at = apart();
    let before = head(&at);
    assert_eq!(refuses(&at, &Op::Abort), "Nothing is in progress.");
    assert!(is_conflict(&try_op(&at, &Op::Merge("topic".into()))));
    let said = refuses(&at, &Op::Merge("topic".into()));
    assert!(said.starts_with("Merging is still in progress"), "{said}");
    assert!(refuses(&at, &Op::ResetFiles(before.clone())).contains("in conflict"));
    assert_eq!(does(&at, &Op::Abort), "Stopped merging and went back");
    assert_eq!((at.text("a.txt").as_str(), head(&at)), ("ours\n", before));
}

#[test]
fn a_merge_says_where_the_branch_was() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "base\n", "Start");
    at.git(&["checkout", "-qb", "topic"]);
    at.commit("b.txt", "b\n", "On topic");
    at.git(&["checkout", "-q", "main"]);
    let merge = Op::Merge("topic".into());
    let said = does(&at, &merge);
    let was = short(&first);
    assert_eq!(
        said,
        format!("Fast-forwarded main to topic \u{b7} it was at {was}")
    );
    at.git(&["checkout", "-q", "topic"]);
    at.commit("c.txt", "c\n", "More");
    at.git(&["checkout", "-q", "main"]);
    let second = at.commit("d.txt", "d\n", "Here too");
    // What is in the way stays, and is named.
    at.write("c.txt", "mine\n");
    let said = refuses(&at, &merge);
    assert!(
        said.starts_with("The merge would overwrite c.txt,"),
        "{said}"
    );
    fs::remove_file(at.root().join("c.txt")).unwrap();
    let said = does(&at, &merge);
    assert_eq!(
        said,
        format!("Merged topic into main \u{b7} it was at {}", short(&second))
    );
    assert!(refuses(&at, &Op::Merge("--abort".into())).starts_with("git doesn't know"));
    assert!(refuses(&at, &Op::Merge("nowhere".into())).starts_with("git doesn't know"));
}

#[test]
fn commits_are_made_again_and_undone() {
    let at = apart();
    let on_topic = at.git(&["rev-parse", "topic~1"]);
    let picked = short(&on_topic);
    let pick = Op::CherryPick(on_topic.clone());
    assert_eq!(
        does(&at, &pick),
        format!("Cherry-picked {picked} onto main")
    );
    assert_eq!(at.text("topic.txt"), "t\n");
    let said = refuses(&at, &pick);
    assert_eq!(said, format!("main already has what {picked} changes."));
    assert_eq!(read(&at).doing, None, "it was given up");
    let own = head(&at);
    let said = refuses(&at, &Op::CherryPick(own.clone()));
    assert_eq!(said, format!("{} is already on main.", short(&own)));
    assert_eq!(
        does(&at, &Op::Revert(own.clone())),
        format!("Reverted {}", short(&own))
    );
    assert!(!at.root().join("topic.txt").exists());
    let said = refuses(&at, &Op::Revert(own.clone()));
    assert_eq!(
        said,
        format!("What {} changes is already undone.", short(&own))
    );
    // One that conflicts is gone on with, or left out.
    let theirs = Op::CherryPick(at.git(&["rev-parse", "topic"]));
    assert!(is_conflict(&try_op(&at, &theirs)));
    assert_eq!(read(&at).doing, Some(Doing::CherryPick));
    does(&at, &settle(&at, Side::Theirs));
    assert_eq!(does(&at, &Op::Continue), "Finished the cherry-pick");
    assert_eq!(at.git(&["log", "-1", "--format=%s"]), "Theirs");
}

#[test]
fn a_merge_is_undone_against_its_first_parent() {
    let at = apart();
    at.git(&["merge", "-q", "-X", "ours", "--no-edit", "topic"]);
    let merge = head(&at);
    does(&at, &Op::Revert(merge.clone()));
    assert!(!at.root().join("topic.txt").exists());
    at.git(&["checkout", "-q", "-b", "elsewhere", "main~2"]);
    does(&at, &Op::CherryPick(merge));
    assert_eq!(at.text("topic.txt"), "t\n");
}

#[test]
fn a_rebase_stops_at_each_conflict() {
    let at = apart();
    at.git(&["checkout", "-q", "topic"]);
    at.commit("a.txt", "theirs again\n", "Theirs again");
    at.git_fails(&["rebase", "-q", "main"]);
    assert_eq!(read(&at).doing, Some(Doing::Rebase));
    does(&at, &settle(&at, Side::Ours));
    // The first is empty now; the next conflicts again.
    let result = try_op(&at, &Op::Continue);
    assert!(is_conflict(&result), "{result:?}");
    assert_eq!(does(&at, &Op::Skip), "Skipped that commit");
    assert_eq!(read(&at).doing, None);
    assert_eq!(at.text("a.txt"), "ours\n");
}

#[test]
fn a_settled_file_keeps_everything_else() {
    let at = Fixture::new();
    let text = |a: &str, b: &str| format!("{a}\r\n\u{e9}\n{}{b}", "same\n".repeat(9));
    let commit = |a: &str, b: &str| {
        at.write("a.sh", text(a, b));
        at.git(&["commit", "-qam", "Change"]);
    };
    at.commit("a.sh", "", "Start");
    commit("base", "base");
    at.git(&["checkout", "-qb", "topic"]);
    commit("theirs", "theirs");
    at.git(&["checkout", "-q", "main"]);
    commit("ours", "ours");
    at.git_fails(&["merge", "-q", "topic"]);
    let first = settle(&at, Side::Theirs);
    let second_seen = settle(&at, Side::Ours);
    assert_eq!(does(&at, &first), "1 left in a.sh");
    // The one that was first is gone, so what was seen there is another now.
    assert!(refuses(&at, &second_seen).starts_with("That conflict has changed"));
    assert_eq!(does(&at, &settle(&at, Side::Ours)), "Resolved a.sh");
    assert_eq!(at.text("a.sh"), text("theirs", "ours") + "\n");
}

#[test]
#[cfg(unix)]
fn a_settled_file_stays_a_program() {
    use std::os::unix::fs::PermissionsExt;
    let at = apart();
    at.git_fails(&["merge", "-q", "topic"]);
    let file = at.root().join("a.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    does(&at, &settle(&at, Side::Theirs));
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn a_stash_that_conflicts_is_kept() {
    let at = Fixture::new();
    at.commit("a.txt", "one\n", "Start");
    at.write("a.txt", "two\n");
    at.git(&["stash", "-q"]);
    at.commit("a.txt", "three\n", "Next");
    let stash = branches(&at.repository()).unwrap().stashes.remove(0);
    assert!(is_conflict(&try_op(&at, &Op::StashPop(stash))));
    assert_eq!(branches(&at.repository()).unwrap().stashes.len(), 1);
}

#[test]
fn leaving_out_a_commit_keeps_other_work() {
    let at = apart();
    at.commit("other.txt", "before\n", "Another file");
    at.git(&["checkout", "-q", "topic"]);
    at.git_fails(&["rebase", "-q", "main"]);
    at.write("other.txt", "an hour of work\n");
    let said = refuses(&at, &Op::Skip);
    assert!(said.contains("your changes to other.txt"), "{said}");
    assert_eq!(at.text("other.txt"), "an hour of work\n");
    assert_eq!(read(&at).doing, Some(Doing::Rebase));
    at.git(&["checkout", "-q", "--", "other.txt"]);
    // What was settled of the commit itself is what is meant to go.
    does(&at, &settle(&at, Side::Theirs));
    assert_eq!(does(&at, &Op::Skip), "Skipped that commit");
    assert_eq!(at.text("a.txt"), "ours\n");
    // Only what is staged is at stake in a cherry-pick.
    let theirs = Op::CherryPick(at.git(&["rev-parse", "ORIG_HEAD"]));
    assert!(is_conflict(&try_op(&at, &theirs)));
    at.write("other.txt", "staged\n");
    at.git(&["add", "other.txt"]);
    assert!(refuses(&at, &Op::Skip).contains("other.txt"));
    at.git(&["reset", "-q", "--", "other.txt"]);
    assert_eq!(does(&at, &Op::Skip), "Skipped that commit");
    assert_eq!(at.text("other.txt"), "staged\n");
}

/// `main` with an ignored file of somebody's own where `topic` has one that is tracked, and a
/// commit there that only changes it.
fn ignored() -> Fixture {
    let at = Fixture::new();
    at.write(".gitignore", "*.key\n");
    at.commit("a.txt", "a\n", "Start");
    at.git(&["checkout", "-qb", "topic"]);
    for text in ["theirs\n", "theirs again\n"] {
        at.write("my.key", text);
        at.git(&["add", "-f", "my.key"]);
        at.git(&["commit", "-qm", "Add a key"]);
    }
    at.git(&["checkout", "-q", "main"]);
    at.commit("b.txt", "b\n", "On main");
    at.write("my.key", "mine\n");
    at
}

#[test]
fn an_ignored_file_is_not_written_over() {
    let at = ignored();
    let topic = || "topic".to_owned();
    let hash = at.git(&["rev-parse", "topic"]);
    let first = at.git(&["rev-parse", "topic~1"]);
    let new = Op::Branch {
        name: "new".into(),
        at: topic(),
        switch: true,
    };
    let before = head(&at);
    for op in [
        Op::Switch(topic()),
        Op::Checkout(hash.clone()),
        new,
        Op::Merge(topic()),
        Op::CherryPick(first),
        Op::CherryPick(hash.clone()),
        Op::Revert(hash.clone()),
        Op::ResetFiles(hash),
    ] {
        let said = refuses(&at, &op);
        assert!(said.contains("my.key"), "{op:?}: {said}");
        assert_eq!(at.text("my.key"), "mine\n", "{op:?}");
        assert_eq!((head(&at), read(&at).doing), (before.clone(), None));
    }
    // One that was put away is no more in the way of a merge than before.
    fs::remove_file(at.root().join("my.key")).unwrap();
    does(&at, &Op::Merge(topic()));
    assert_eq!(at.text("my.key"), "theirs again\n");
    // What a stash holds is no different.
    at.write("own.key", "stashed\n");
    at.git(&["add", "-f", "own.key"]);
    at.git(&["stash", "-q"]);
    at.write("own.key", "mine\n");
    let stash = branches(&at.repository()).unwrap().stashes.remove(0);
    for op in [Op::StashApply(stash.clone()), Op::StashPop(stash)] {
        assert!(refuses(&at, &op).contains("own.key"));
        assert_eq!(at.text("own.key"), "mine\n");
    }
}
