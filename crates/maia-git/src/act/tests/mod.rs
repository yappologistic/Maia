use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use maia_base::Wake;

use super::*;
use crate::branches::branches;
use crate::testing::Fixture;
use crate::work::{List, Work, work, work_diff};

mod remotes;
mod stops;

fn try_op(at: &Fixture, op: &Op) -> Result<String, Refused> {
    run(&at.repository(), op, &[], &|path| {
        panic!("nothing was to go to the trash: {}", path.display())
    })
}

/// The same once the person has said yes to the repository's own programs.
fn agreeing(at: &Fixture, op: &Op) -> Result<String, Refused> {
    let Err(Refused::OwnPrograms(list)) = try_op(at, op) else {
        panic!("{op:?} was to ask first");
    };
    run(&at.repository(), op, &list, &|_| Ok(()))
}

fn does(at: &Fixture, op: &Op) -> String {
    try_op(at, op).unwrap_or_else(|refused| panic!("{op:?}: {refused:?}"))
}

fn refuses(at: &Fixture, op: &Op) -> String {
    match try_op(at, op) {
        Ok(said) => panic!("{op:?} was to be refused: {said}"),
        Err(refused) => refused.to_string(),
    }
}

fn read(at: &Fixture) -> Work {
    work(&at.repository()).unwrap()
}

fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

fn commit(summary: &str) -> Op {
    Op::Commit {
        summary: summary.into(),
        body: String::new(),
        amend: false,
    }
}

fn head(at: &Fixture) -> String {
    at.git(&["rev-parse", "HEAD"])
}

/// Files with one changed, one gone and one new.
fn changed() -> Fixture {
    let at = Fixture::new();
    at.write("gone.txt", "x\n");
    at.commit("a.txt", "one\ntwo\n", "Start");
    at.write("a.txt", "one\nTWO\n");
    fs::remove_file(at.root().join("gone.txt")).unwrap();
    at.write("new/file.txt", "new\n");
    at
}

#[test]
fn files_go_into_the_index_and_out() {
    let at = changed();
    let one = Op::Stage(paths(&["a.txt"]));
    assert_eq!(does(&at, &one), "Staged a.txt");
    assert_eq!(
        does(&at, &Op::Stage(paths(&["gone.txt", "new/"]))),
        "Staged 2 files"
    );
    assert_eq!((read(&at).staged.len(), read(&at).unstaged.len()), (3, 0));
    let out = Op::Unstage(paths(&["new/file.txt"]));
    assert_eq!(does(&at, &out), "Unstaged file.txt");
    assert_eq!(does(&at, &Op::UnstageAll), "Unstaged everything");
    assert_eq!(read(&at).staged.len(), 0);
    assert_eq!(does(&at, &Op::StageAll), "Staged every change");
    assert_eq!(read(&at).staged.len(), 3);
    assert!(!one.moved(&Ok(String::new())));
    // A name that looks like a pattern is a name.
    at.write("[b].txt", "in brackets\n");
    at.write("b.txt", "b\n");
    does(&at, &Op::Stage(paths(&["[b].txt"])));
    assert_eq!(read(&at).unstaged.len(), 1);
    for outside in ["../a.txt", "new/../b.txt", "/etc/passwd", "."] {
        let said = refuses(&at, &Op::Stage(paths(&[outside])));
        assert_eq!(said, "That path leads out of the work tree");
    }
}

#[test]
fn before_the_first_commit_files_come_out_as_well() {
    let at = Fixture::new();
    at.write("a.txt", "a\n");
    at.write("b.txt", "b\n");
    does(&at, &Op::StageAll);
    does(&at, &Op::Unstage(paths(&["a.txt"])));
    assert_eq!(read(&at).staged.len(), 1);
    does(&at, &Op::UnstageAll);
    assert_eq!(
        (read(&at).staged.len(), at.text("a.txt").as_str()),
        (0, "a\n")
    );
    assert_eq!(refuses(&at, &commit("Nothing")), "Nothing is staged");
}

#[test]
fn a_patch_of_a_file_that_changed_since_is_refused() {
    let at = Fixture::new();
    at.commit("a.txt", "one\ntwo\n", "Start");
    at.write("a.txt", "one\nTWO\n");
    let file = read(&at).unstaged.remove(0);
    let diff = work_diff(&at.repository(), &file, List::Unstaged).unwrap();
    let patch = diff.diff.patch(0, crate::diff::Direction::Stage).unwrap();
    assert_eq!(does(&at, &Op::Part(patch.clone())), "Staged the hunk");
    assert_eq!(read(&at).unstaged.len(), 0);
    assert!(refuses(&at, &Op::Part(patch)).contains("does not apply"));
}

#[test]
fn what_is_discarded_can_be_found_again() {
    let at = changed();
    at.git(&["add", "gone.txt"]);
    let work = read(&at);
    let discard = |path: &str| {
        let mut files = work.unstaged.iter();
        let file = files.find(|file| file.path == Path::new(path));
        Discard::of(file.unwrap()).unwrap()
    };
    let tracked = discard("a.txt");
    assert!(
        tracked
            .question()
            .starts_with("Discard the changes to a.txt?")
    );
    let said = does(&at, &Op::Discard(tracked.clone()));
    assert_eq!(
        said,
        "Discarded the changes to a.txt \u{b7} kept in the stash"
    );
    assert_eq!(at.text("a.txt"), "one\ntwo\n");
    assert_eq!(read(&at).staged.len(), 1, "what is staged stays");
    let kept = at.git(&["stash", "list", "--format=%s"]);
    assert_eq!(kept, "On main: Discarded in Maia: a.txt");
    assert_eq!(at.git(&["show", "stash@{0}:a.txt"]), "one\nTWO");
    let again = refuses(&at, &Op::Discard(tracked));
    assert!(again.starts_with("There was nothing to discard"), "{again}");
    // A file git doesn't know is in no stash.
    let untracked = discard("new");
    let bin = maia_base::words::THE_BIN;
    assert_eq!(untracked.question(), format!("Move new to {bin}?"));
    let binned = Mutex::new(Vec::new());
    let trash = |path: &Path| {
        binned.lock().unwrap().push(path.to_owned());
        Ok(())
    };
    let op = Op::Discard(untracked);
    let said = run(&at.repository(), &op, &[], &trash).unwrap();
    assert_eq!(said, format!("Moved new to {bin}"));
    assert_eq!(*binned.lock().unwrap(), [at.root().join("new")]);
    // Staged since: it is no longer what was seen.
    at.git(&["add", "new"]);
    assert!(refuses(&at, &op).starts_with("git knows that file by now"));
}

#[test]
fn commits_say_what_was_typed() {
    let at = changed();
    does(&at, &Op::StageAll);
    assert_eq!(refuses(&at, &commit("  ")), "Write a summary first");
    let op = Op::Commit {
        summary: " Change things ".into(),
        body: "#1 is a number, no comment.\n\nMore.\n\n".into(),
        amend: false,
    };
    let said = does(&at, &op);
    assert_eq!(
        said,
        format!("Committed {}", at.git(&["rev-parse", "--short", "HEAD"]))
    );
    assert!(op.moved(&Ok(said)));
    let message = at.git(&["log", "-1", "--format=%B"]);
    assert_eq!(
        message,
        "Change things\n\n#1 is a number, no comment.\n\nMore."
    );
    assert_eq!(refuses(&at, &commit("Again")), "Nothing is staged");
    let before = head(&at);
    let amend = Op::Commit {
        summary: "Change some things".into(),
        body: String::new(),
        amend: true,
    };
    assert!(does(&at, &amend).starts_with("Amended "));
    assert_eq!(at.git(&["rev-list", "--count", "HEAD"]), "2");
    assert_ne!(head(&at), before);
}

#[test]
fn a_hook_that_says_no_is_heard() {
    let at = changed();
    at.write(".git/hooks/pre-commit", "");
    let hook = at.script("hook", "echo 'tests failed: 3'; exit 1");
    fs::copy(hook, at.root().join(".git/hooks/pre-commit")).unwrap();
    // Staging and unstaging run none.
    fs::copy(
        at.trap("index"),
        at.root().join(".git/hooks/post-index-change"),
    )
    .unwrap();
    does(&at, &Op::StageAll);
    does(&at, &Op::UnstageAll);
    assert!(!at.ran("index"));
    does(&at, &Op::StageAll);
    let Err(refused) = agreeing(&at, &commit("Try")) else {
        panic!("the hook says no");
    };
    assert_eq!(refused.to_string(), "tests failed: 3");
    assert_eq!(at.git(&["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn a_change_that_is_stopped_leaves_no_lock_behind() {
    let at = changed();
    does(&at, &Op::StageAll);
    let hook = at.script("hook", "echo started > ../started; sleep 60");
    at.write(".git/hooks/pre-commit", "");
    fs::copy(hook, at.root().join(".git/hooks/pre-commit")).unwrap();
    let mut changes = Changes::new(|_| Ok(()), Wake::none());
    let repository = at.repository();
    let Err(Refused::OwnPrograms(agreed)) = try_op(&at, &commit("Slow")) else {
        panic!("the hook was to be asked about");
    };
    assert!(changes.ask(
        &repository,
        commit("Slow"),
        "Couldn't commit",
        agreed,
        ((), ())
    ));
    assert!(changes.ask(
        &repository,
        Op::UnstageAll,
        "Couldn't unstage",
        Vec::new(),
        ((), ())
    ));
    assert_eq!(changes.doing(at.root()), Some("Committing\u{2026}"));
    let begun = Instant::now();
    while !at.outside("started").exists() {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(changes.finished().is_empty() && changes.is_busy(at.root()));
    changes.stop(at.root());
    let mut done = Vec::new();
    while done.len() < 2 {
        assert!(begun.elapsed() < Duration::from_secs(20));
        done.extend(changes.finished());
        std::thread::sleep(Duration::from_millis(2));
    }
    // The second waited for its turn, and found no lock.
    assert_eq!(done[0].title, "Couldn't commit");
    assert!(done[0].result.is_err());
    assert_eq!(done[1].result.as_ref().unwrap(), "Unstaged everything");
    assert!(!changes.is_busy(at.root()));
}

#[test]
fn branches_are_made_and_named_and_switched_to() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "a\n", "Start");
    let second = at.commit("a.txt", "b\n", "Next");
    assert_eq!(
        does(&at, &Op::Create(" topic ".into())),
        "Created and switched to topic"
    );
    assert_eq!(at.git(&["branch", "--show-current"]), "topic");
    assert_eq!(does(&at, &Op::Switch("main".into())), "Switched to main");
    let branch = |name: &str, switch| Op::Branch {
        name: name.into(),
        at: first.clone(),
        switch,
    };
    let place = short(&first);
    assert_eq!(
        does(&at, &branch("old", false)),
        format!("Created old at {place}")
    );
    let said = does(&at, &branch("older", true));
    assert_eq!(said, format!("Created older at {place} and switched to it"));
    assert_eq!(at.text("a.txt"), "a\n");
    let rename = Op::RenameBranch {
        from: "older".into(),
        to: "oldest".into(),
    };
    assert_eq!(does(&at, &rename), "Renamed older to oldest");
    let said = does(&at, &Op::Checkout(second.clone()));
    assert_eq!(
        said,
        format!("Checked out {}, on no branch", short(&second))
    );
    for bad in ["", "-f", "a..b", "two words", "HEAD", "x.lock"] {
        let said = refuses(&at, &Op::Create(bad.into()));
        assert!(said.contains("name"), "{bad}: {said}");
    }
    for bad in ["-", "--detach", "-c"] {
        assert!(refuses(&at, &Op::Switch(bad.into())).starts_with("git doesn't know"));
    }
    // git says itself what is in the way.
    at.write("a.txt", "mine\n");
    assert!(refuses(&at, &Op::Switch("old".into())).contains("a.txt"));
    assert_eq!(at.text("a.txt"), "mine\n");
}

#[test]
fn a_branch_with_its_own_commits_is_deleted_only_when_seen() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    at.git(&["branch", "same"]);
    at.git(&["checkout", "-qb", "topic"]);
    let own = at.commit("a.txt", "b\n", "Only here");
    at.git(&["checkout", "-q", "main"]);
    let start = head(&at);
    let said = does(&at, &Op::DeleteBranch("same".into()));
    assert_eq!(
        said,
        format!("Deleted same \u{b7} it was at {}", short(&start))
    );
    let delete = Op::DeleteBranch("topic".into());
    let Err(Refused::Unmerged(seen)) = try_op(&at, &delete) else {
        panic!("it was to be asked about");
    };
    assert_eq!((seen.name(), seen.at()), ("topic", own.as_str()));
    // It moves on before the answer.
    at.git(&[
        "update-ref",
        "refs/heads/topic",
        &at.git(&["rev-parse", "topic"]),
    ]);
    at.git(&["checkout", "-q", "topic"]);
    at.commit("a.txt", "c\n", "One more");
    at.git(&["checkout", "-q", "main"]);
    let stale = Op::DeleteUnmerged(seen);
    assert!(refuses(&at, &stale).starts_with("topic has moved on"));
    let Err(Refused::Unmerged(seen)) = try_op(&at, &delete) else {
        panic!("it was to be asked about");
    };
    // Another branch keeps its commits, so nothing would be lost.
    at.git(&["branch", "copy", "topic"]);
    assert!(does(&at, &Op::DeleteBranch("copy".into())).starts_with("Deleted copy"));
    assert!(does(&at, &Op::DeleteUnmerged(seen)).starts_with("Deleted topic"));
}

#[test]
fn tags_have_a_message_or_none() {
    let at = Fixture::new();
    let hash = at.commit("a.txt", "a\n", "Start");
    let tag = |name: &str, message: &str| Op::Tag {
        name: name.into(),
        at: hash.clone(),
        message: message.into(),
    };
    let said = does(&at, &tag("v1", ""));
    assert_eq!(said, format!("Tagged {} as v1", short(&hash)));
    does(&at, &tag("v2", "The second\n\n# of them"));
    assert_eq!(at.git(&["cat-file", "-t", "v1"]), "commit");
    let message = at.git(&["tag", "-l", "--format=%(contents)", "v2"]);
    assert_eq!(message.trim(), "The second\n\n# of them");
    let said = does(&at, &Op::DeleteTag("v1".into()));
    assert_eq!(
        said,
        format!("Deleted the tag v1 \u{b7} it was at {}", short(&hash))
    );
    assert!(refuses(&at, &tag("a b", "")).contains("can't be a tag name"));
}

#[test]
fn a_reset_loses_nothing() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "one\n", "Start");
    at.commit("a.txt", "two\n", "Next");
    let last = at.commit("later.txt", "later\n", "Later");
    let said = does(&at, &Op::ResetBranch(first.clone()));
    let expected = format!(
        "Reset main to {} \u{b7} it was at {}",
        short(&first),
        short(&last)
    );
    assert_eq!(said, expected);
    assert_eq!(at.text("a.txt"), "two\n", "the files stay");
    let said = does(&at, &Op::ResetFiles(first.clone()));
    assert!(said.ends_with(", your changes kept in the stash"), "{said}");
    assert_eq!(at.text("a.txt"), "one\n");
    assert_eq!(at.git(&["show", "stash@{0}:a.txt"]), "two");
    let kept = at.git(&["stash", "list", "--format=%s"]);
    assert_eq!(kept, "On main: Before resetting main in Maia");
    // A file git doesn't know is in no stash, and git would write over it without a word.
    at.write("later.txt", "mine\n");
    let said = refuses(&at, &Op::ResetFiles(last.clone()));
    assert!(said.contains("later.txt"), "{said}");
    assert_eq!(
        (at.text("later.txt").as_str(), head(&at)),
        ("mine\n", first)
    );
    fs::remove_file(at.root().join("later.txt")).unwrap();
    assert!(
        !does(&at, &Op::ResetFiles(last)).contains("stash"),
        "nothing to keep"
    );
}

#[test]
fn a_reset_minds_folders_and_files_in_the_way() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "one\n", "Start");
    let last = at.commit("x/y/z.txt", "z\n", "Deep");
    let deep: PathBuf = ["x", "y", "z.txt"].iter().collect();
    let deep = deep.display().to_string();
    does(&at, &Op::ResetFiles(first));
    let _ = fs::remove_dir_all(at.root().join("x"));
    at.write("x", "a file where a folder is to be\n");
    assert!(refuses(&at, &Op::ResetFiles(last.clone())).contains("overwrite x,"));
    fs::remove_file(at.root().join("x")).unwrap();
    at.write("x/y/z.txt/mine", "a folder where a file is to be\n");
    assert!(refuses(&at, &Op::ResetFiles(last.clone())).contains(&deep));
    fs::remove_dir_all(at.root().join("x")).unwrap();
    // One that is ignored is no less the person's.
    at.write(".git/info/exclude", "x\n");
    at.write("x/y/z.txt", "secret\n");
    assert!(refuses(&at, &Op::ResetFiles(last)).contains(&deep));
    assert_eq!(at.text("x/y/z.txt"), "secret\n");
}

#[test]
fn stashes_are_the_ones_that_were_listed() {
    let at = Fixture::new();
    at.commit("a.txt", "one\n", "Start");
    at.write("a.txt", "two\n");
    at.git(&["stash", "-q"]);
    let stashes = || branches(&at.repository()).unwrap().stashes;
    let first = stashes().remove(0);
    assert_eq!(
        does(&at, &Op::StashApply(first.clone())),
        "Applied stash@{0}"
    );
    assert_eq!(at.text("a.txt"), "two\n");
    at.write("a.txt", "three\n");
    at.git(&["stash", "-q"]);
    // It is stash@{1} by now.
    let stale = Op::StashDrop(first.clone());
    assert!(refuses(&at, &stale).starts_with("The stash list has changed"));
    assert_eq!(stashes().len(), 2);
    let second = stashes().remove(0);
    let said = does(&at, &Op::StashPop(second));
    assert_eq!(said, "Applied and dropped stash@{0}");
    let said = does(&at, &Op::StashDrop(stashes().remove(0)));
    let expected = format!("Dropped stash@{{0}} \u{b7} it was {}", short(&first.hash));
    assert_eq!(said, expected);
}

#[test]
fn a_change_is_for_the_branch_that_was_named() {
    let at = Fixture::new();
    let first = at.commit("a.txt", "one\n", "Start");
    at.git(&["branch", "other"]);
    let last = at.commit("a.txt", "two\n", "Next");
    // A branch with a tag of the same name is still that branch.
    at.git(&["tag", "main", &first]);
    at.git(&["checkout", "-q", "other", "--"]);
    let other = at.commit("b.txt", "b\n", "On other");
    for op in [
        Op::ResetBranch(first.clone()),
        Op::ResetFiles(first.clone()),
        Op::Merge("refs/heads/main".into()),
        Op::CherryPick(last.clone()),
        Op::Revert(first.clone()),
    ] {
        let said = refuses(&at, &op.on("main"));
        assert_eq!(
            said,
            "This was meant for main, but the work tree is on other by now. Look again."
        );
        assert_eq!(head(&at), other);
    }
    at.git(&["checkout", "-q", &last]);
    let reset = Op::ResetFiles(first.clone()).on("main");
    assert!(refuses(&at, &reset).contains("on no branch by now"));
    at.git(&["checkout", "-q", "main", "--"]);
    assert_eq!(reset.doing(), None);
    does(&at, &reset);
    assert_eq!(head(&at), first);
}
