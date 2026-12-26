//! Closing the window while git changes something.

use rune::QuitResponse;

use maia_git::act::Op;

use super::*;
use crate::quit::Quits;

/// A commit that is being made: a hook waits until there is a file called `go`, but
/// not for ever.
fn commits_slowly() -> Stage {
    let mut stage = Stage::harbor(demo::changed);
    maia_testkit::stand_in(
        &stage.path("harbor/.git/hooks"),
        "pre-commit",
        "echo > .git/begun; n=0\n\
         while [ -d .git ] && [ ! -e .git/go ] && [ $n -lt 1500 ]; do n=$((n+1)); sleep 0.02; done",
    );
    stage.app().pages.fills = true;
    stage.run(Command::GitChanges);
    stage.press("home");
    stage.press("up");
    stage.write("Slow");
    stage.press("ctrl enter");
    until(&mut stage, |stage| stage.shows("Run Them"));
    stage.window.click("refusal/run");
    stage.soon("the hook runs", |stage| stage.is("harbor/.git/begun"));
    stage
}

fn last(stage: &Stage) -> String {
    stage.git(&["log", "-1", "--format=%s"])
}

/// The window is told to close and asks what becomes of the commit.
fn is_asked(stage: &mut Stage) {
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.soon("the question", |stage| {
        stage.shows("Committing is not done yet")
    });
}

#[test]
fn the_window_goes_once_a_commit_is_made() {
    let mut stage = commits_slowly();
    is_asked(&mut stage);
    stage.window.click("ask/1");
    assert_eq!(stage.app().quitting.quits, Quits::WhenDone);
    stage.write_file(".git/go", "");
    stage.soon("the commit is made", |stage| {
        last(stage) == "Slow" && !stage.window.state.git.is_changing()
    });
    assert_eq!(stage.app().quitting.quits, Quits::No, "it was told to go");
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
}

#[test]
fn a_commit_that_is_stopped_leaves_no_lock_behind() {
    let mut stage = commits_slowly();
    let before = last(&stage);
    is_asked(&mut stage);
    stage.window.click("ask/0");
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
    stage.app().finish_jobs();
    assert_eq!(last(&stage), before);
    assert!(!stage.is("harbor/.git/index.lock"));
    assert_ne!(stage.git(&["diff", "--cached", "--name-only"]), "");
}

/// What is done in a moment is not asked about, nor cut short when the window has to go.
#[test]
fn a_short_change_is_seen_through() {
    let mut stage = Stage::harbor(demo::changed);
    let ask = |stage: &mut Stage, op: Op| {
        let repository = stage
            .window
            .state
            .tab()
            .status()
            .unwrap()
            .repository()
            .clone();
        let app = stage.app();
        app.change_repository(&repository, op, "Couldn't do it");
    };
    ask(&mut stage, Op::StageAll);
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.soon("all is staged", |stage| {
        !stage.window.state.git.is_changing()
    });
    assert!(stage.app().over.dialog.is_none());
    assert_eq!(stage.git(&["diff", "--name-only"]), "");
    ask(&mut stage, Op::UnstageAll);
    stage.app().finish_jobs();
    assert_eq!(stage.git(&["diff", "--cached", "--name-only"]), "");
}

#[test]
fn the_window_stays_to_say_what_went_wrong() {
    let mut stage = commits_slowly();
    is_asked(&mut stage);
    stage.window.click("ask/1");
    // Something else takes the place of the branch meanwhile, so that git refuses.
    stage.write_file(".git/refs/heads/main.lock", "");
    stage.write_file(".git/go", "");
    stage.soon("it is told", |stage| stage.shows("Couldn't commit"));
    assert_eq!(stage.app().quitting.quits, Quits::No);
    assert_ne!(last(&stage), "Slow");
}
