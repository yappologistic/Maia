//! Sending and fetching, with a second clone as the other person.

use super::*;

/// A work tree with a remote, and another clone of it.
fn with_remote() -> (Fixture, PathBuf) {
    let at = Fixture::new();
    at.commit("a.txt", "one\n", "Start");
    let (remote, other) = (at.outside("remote.git"), at.outside("other"));
    let (remote, other_name) = (remote.to_str().unwrap(), other.to_str().unwrap());
    at.git(&["init", "-q", "--bare", remote]);
    at.git(&["remote", "add", "origin", remote]);
    assert_eq!(does(&at, &Op::Push), "Published main to origin");
    at.git(&["clone", "-q", remote, other_name]);
    (at, other)
}

fn theirs(at: &Fixture, other: &Path, path: &str, subject: &str) {
    fs::write(other.join(path), format!("{subject}\n")).unwrap();
    at.git_in(other, &["add", "-A"]);
    at.git_in(other, &["commit", "-qm", subject]);
    at.git_in(other, &["push", "-q"]);
}

#[test]
fn work_goes_to_the_remote_and_comes_from_it() {
    let (at, other) = with_remote();
    assert_eq!(does(&at, &Op::Push), "Nothing to push");
    assert_eq!(
        does(&at, &Op::Pull(Pull::ForwardOnly)),
        "Already up to date"
    );
    theirs(&at, &other, "b.txt", "Theirs");
    theirs(&at, &other, "c.txt", "More of theirs");
    assert_eq!(does(&at, &Op::Fetch), "Fetched: 2 commits to pull");
    assert_eq!(does(&at, &Op::Pull(Pull::ForwardOnly)), "Pulled 2 commits");
    assert_eq!(does(&at, &Op::Fetch), "Fetched: up to date");
    at.commit("d.txt", "d\n", "Ours");
    assert_eq!(does(&at, &Op::Push), "Pushed 1 commit to origin/main");
    let there = at.git_in(&other, &["ls-remote", "origin", "main"]);
    assert!(there.starts_with(&head(&at)));
}

#[test]
fn two_that_moved_on_are_joined_as_asked() {
    for (how, said, commits) in [
        (Pull::Merge, "Merged origin/main", "4"),
        (Pull::Rebase, "Rebased onto origin/main", "3"),
    ] {
        let (at, other) = with_remote();
        theirs(&at, &other, "b.txt", "Theirs");
        at.commit("c.txt", "c\n", "Ours");
        let forward = try_op(&at, &Op::Pull(Pull::ForwardOnly));
        assert!(matches!(forward, Err(Refused::Diverged)), "{forward:?}");
        assert_eq!(does(&at, &Op::Pull(how)), said);
        assert_eq!(at.git(&["rev-list", "--count", "HEAD"]), commits);
    }
}

#[test]
fn a_pull_stops_at_conflicts() {
    let (at, other) = with_remote();
    theirs(&at, &other, "a.txt", "Theirs");
    at.commit("a.txt", "ours\n", "Ours");
    let result = try_op(&at, &Op::Pull(Pull::Rebase));
    assert!(matches!(result, Err(Refused::Conflicts)));
    assert_eq!(read(&at).doing, Some(Doing::Rebase));
    does(&at, &Op::Abort);
    at.write("a.txt", "not committed\n");
    at.git(&["reset", "-q", "--soft", "HEAD~1"]);
    let said = refuses(&at, &Op::Pull(Pull::ForwardOnly));
    assert!(said.contains("a.txt"), "{said}");
    assert_eq!(at.text("a.txt"), "not committed\n");
}

#[test]
fn a_remote_is_replaced_only_as_it_was_seen() {
    let (at, other) = with_remote();
    theirs(&at, &other, "b.txt", "Theirs");
    at.commit("c.txt", "c\n", "Ours");
    let behind = |at: &Fixture| match try_op(at, &Op::Push) {
        Err(Refused::Behind(replace)) => replace,
        other => panic!("{other:?}"),
    };
    let unseen = behind(&at);
    assert_eq!(unseen.upstream(), "origin/main");
    // Nothing of theirs was fetched yet, so nobody can have seen it.
    let said = refuses(&at, &Op::PushReplacing(unseen.clone()));
    assert!(said.starts_with("origin/main changed since"), "{said}");
    does(&at, &Op::Fetch);
    // A fetch since then doesn't make it seen either.
    assert!(refuses(&at, &Op::PushReplacing(unseen)).starts_with("origin/main changed"));
    let seen = behind(&at);
    let said = does(&at, &Op::PushReplacing(seen));
    assert_eq!(said, "Pushed, replacing origin/main");
    let there = at.git_in(&other, &["ls-remote", "origin", "main"]);
    assert!(there.starts_with(&head(&at)));
}

#[test]
fn a_remote_branch_is_followed_by_a_new_one() {
    let (at, other) = with_remote();
    at.git_in(&other, &["checkout", "-qb", "topic/x"]);
    at.git_in(&other, &["push", "-q", "-u", "origin", "topic/x"]);
    does(&at, &Op::Fetch);
    assert_eq!(
        does(&at, &Op::Track("origin/topic/x".into())),
        "Switched to topic/x"
    );
    let found = branches(&at.repository()).unwrap().local;
    let topic = found.iter().find(|branch| branch.is_current).unwrap();
    assert_eq!(
        (&*topic.name, &*topic.upstream),
        ("topic/x", "origin/topic/x")
    );
}

#[test]
fn a_remote_with_a_slash_in_its_name_gives_none_of_it_to_the_branch() {
    let (at, other) = with_remote();
    at.git_in(&other, &["checkout", "-qb", "topic/x"]);
    at.git_in(&other, &["push", "-q", "-u", "origin", "topic/x"]);
    at.git(&["remote", "rename", "origin", "my/fork"]);
    does(&at, &Op::Fetch);
    assert_eq!(
        does(&at, &Op::Track("my/fork/topic/x".into())),
        "Switched to topic/x"
    );
}

#[test]
fn where_there_is_nothing_to_sync_with_it_is_said() {
    let at = Fixture::new();
    at.commit("a.txt", "a\n", "Start");
    let no_remote = "This repository has no remote to send it to.";
    assert_eq!(refuses(&at, &Op::Push), no_remote);
    assert!(refuses(&at, &Op::Fetch).starts_with("This repository has no remote"));
    let said = refuses(&at, &Op::Pull(Pull::Merge));
    assert!(
        said.starts_with("main doesn't track a remote branch"),
        "{said}"
    );
    let gone = at.outside("gone");
    for name in ["one", "two"] {
        at.git(&["remote", "add", name, gone.to_str().unwrap()]);
    }
    assert!(refuses(&at, &Op::Push).starts_with("There are several remotes"));
    let said = refuses(&at, &Op::Fetch);
    assert_eq!(said, "The remote isn't there, or you can't see it.");
    at.git(&["checkout", "-q", "--detach"]);
    assert!(refuses(&at, &Op::Push).starts_with("HEAD isn't on a branch"));
}

#[test]
fn a_pull_leaves_ignored_files_alone() {
    for how in [Pull::ForwardOnly, Pull::Merge, Pull::Rebase] {
        let (at, other) = with_remote();
        fs::write(at.root().join(".git/info/exclude"), "*.key\n").unwrap();
        theirs(&at, &other, "my.key", "Theirs");
        at.write("my.key", "mine\n");
        if how != Pull::ForwardOnly {
            at.commit("b.txt", "b\n", "Ours");
        }
        let said = refuses(&at, &Op::Pull(how));
        assert!(
            said.starts_with("The pull would overwrite my.key,"),
            "{how:?}: {said}"
        );
        assert_eq!(at.text("my.key"), "mine\n");
        fs::remove_file(at.root().join("my.key")).unwrap();
        does(&at, &Op::Pull(how));
        assert_eq!(at.text("my.key"), "Theirs\n");
        if how == Pull::Merge {
            assert_eq!(
                at.git(&["log", "-1", "--format=%s"]),
                "Merge remote-tracking branch 'origin/main'"
            );
        }
    }
}
