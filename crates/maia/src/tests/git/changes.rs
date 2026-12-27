use std::path::{Path, PathBuf};

use super::*;

fn changes(make: fn(&Path, &Tools) -> std::io::Result<()>) -> Stage {
    let mut stage = Stage::harbor(make);
    stage.app().pages.fills = true;
    stage.run(Command::GitChanges);
    stage
}

fn staged(stage: &Stage) -> String {
    stage.git(&["diff", "--cached", "--name-only"])
}

/// Waits until `check` holds for what is staged, and the page lists just that.
fn until_staged(stage: &mut Stage, check: impl Fn(&str) -> bool) {
    until(stage, |stage| {
        let staged = staged(stage);
        let app = &stage.window.state;
        let changes = crate::git::changes_in(app, app.panels.active());
        let listed = changes
            .map(crate::git::ChangesPart::staged)
            .unwrap_or_default();
        check(&staged) && listed == staged.lines().map(Path::new).collect::<Vec<_>>()
    });
}

/// Whether the file the keyboard is at is staged, and its name.
fn at(stage: &Stage) -> Option<(bool, PathBuf)> {
    let app = &stage.window.state;
    let changes = crate::git::changes_in(app, app.panels.active());
    let (is_staged, path) = changes?.at_named()?;
    Some((is_staged, path.to_owned()))
}

/// Goes down until the keyboard is at the file `name` that is not staged.
fn go_down_to(stage: &mut Stage, name: &str) {
    stage.press("home");
    for _ in 0..20 {
        if at(stage) == Some((false, name.into())) {
            return;
        }
        stage.press("down");
    }
    panic!("{name} is not in the list");
}

#[test]
fn a_narrow_page_goes_from_change_to_change() {
    let mut stage = Stage::harbor_sized((640.0, 480.0), demo::changed);
    stage.run(Command::GitChanges);
    go_down_to(&mut stage, "notes.txt");
    stage.press("enter");
    assert!(stage.shows("Ask the pilots about the new buoy.") && !stage.shows("Stage All"));
    tap(&mut stage, "step/-1");
    until(&mut stage, |stage| {
        stage.shows("use std::time::{Duration, SystemTime};")
    });
    tap(&mut stage, "step/1");
    until(&mut stage, |stage| {
        stage.shows("Ask the pilots about the new buoy.")
    });
}

/// The page beside a list says which parts it has, though its branch loses its name.
#[test]
fn the_names_of_the_parts_are_whole_beside_a_list() {
    let wide = |size: (f32, f32)| {
        let mut stage = Stage::harbor_sized(size, demo::changed);
        stage.run(Command::GitHistory);
        let texts = stage.window.elements().into_iter().filter(|el| !el.exiting);
        let is_part = |text: &str| text == "History" || text.starts_with("Changes ");
        let parts = texts.filter(|el| el.text.as_deref().is_some_and(is_part));
        parts.map(|el| el.rect[2]).collect::<Vec<_>>()
    };
    let whole = wide((1920.0, 900.0));
    assert_eq!(whole.len(), 2);
    assert_eq!(wide((900.0, 768.0)), whole);
    assert_eq!(wide((1024.0, 768.0)), whole);
}

#[test]
fn both_lists_and_the_change_are_shown() {
    let mut stage = changes(demo::changed);
    for words in [
        "Staged",
        "Changes",
        "arrivals.csv",
        "notes.txt",
        "Unstage All",
        "Stage All",
        "One over the gate",
        "Commit",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    stage.run(Command::GitChanges);
    assert!(!stage.shows("Stage All"), "again closes it");
}

#[test]
fn files_go_from_one_list_to_the_other() {
    let mut stage = changes(demo::changed);
    go_down_to(&mut stage, "src/main.rs");
    // Who reads the change goes along with it.
    stage.press("enter");
    stage.press("space");
    until(&mut stage, |stage| stage.shows("Unstage File"));
    assert!(staged(&stage).contains("src/main.rs"));
    stage.press("space");
    until_staged(&mut stage, |staged| !staged.contains("src/main.rs"));
    stage.press("left");
    // In the list the keyboard stays at its place, where the next file is then.
    let next = |stage: &mut Stage| {
        stage.press("down");
        let next = at(stage);
        stage.press("up");
        next
    };
    let (here, after) = (at(&stage), next(&mut stage));
    assert_ne!(here, after);
    stage.press("space");
    until_staged(&mut stage, |staged| staged.contains("src/main.rs"));
    assert_eq!(at(&stage), after);
    tap(&mut stage, "tick/0/2");
    until_staged(&mut stage, |staged| !staged.contains("src/main.rs"));
    // With the tick box and with the buttons of the lists.
    tap(&mut stage, "tick/0/1");
    until_staged(&mut stage, |staged| !staged.contains("docs/watch.md"));
    tap(&mut stage, "all/1");
    until_staged(&mut stage, |staged| staged.contains("notes.txt"));
    tap(&mut stage, "all/0");
    until(&mut stage, |stage| staged(stage).is_empty());
}

#[test]
fn hunks_and_lines_are_staged_alone() {
    let mut stage = changes(demo::changed);
    go_down_to(&mut stage, "src/tide.rs");
    let cached = |stage: &Stage| stage.git(&["diff", "--cached", "-U0", "src/tide.rs"]);
    assert!(!cached(&stage).contains("SystemTime"));
    tap(&mut stage, "hunk/0");
    until(&mut stage, |stage| cached(stage).contains("SystemTime"));
    assert!(
        !cached(&stage).contains("deep ship"),
        "the other hunk stays"
    );
    until(&mut stage, |stage| !stage.shows("SystemTime"));
    // One line of what is left.
    let line = |stage: &Stage, words: &str| {
        let app = &stage.window.state;
        let changes = crate::git::changes_in(app, app.panels.active()).unwrap();
        changes.line_with(words).unwrap()
    };
    let at = line(&stage, "Whether a deep ship");
    tap(&mut stage, &format!("line/{at}"));
    assert!(stage.shows("Stage 1 Line"));
    tap(&mut stage, "hunk/0");
    until(&mut stage, |stage| cached(stage).contains("deep ship"));
    assert!(!cached(&stage).contains("RANGE / 2.4"));
}

#[test]
fn a_change_is_given_up_after_a_question() {
    let mut stage = changes(demo::changed);
    go_down_to(&mut stage, "src/main.rs");
    stage.press("delete");
    assert!(stage.shows("Discard"));
    stage.press("escape");
    assert!(stage.git(&["diff", "--name-only"]).contains("src/main.rs"));
    stage.press("delete");
    stage.click("confirm/yes");
    until(&mut stage, |stage| {
        !stage.git(&["diff", "--name-only"]).contains("src/main.rs")
    });
}

#[test]
fn a_commit_is_made_and_the_history_comes_back() {
    let mut stage = Stage::harbor(demo::clean);
    stage.write_file("README.md", "# Harbor\n");
    stage.run(Command::GitHistory);
    until(&mut stage, |stage| stage.shows("Uncommitted changes"));
    stage.press("home");
    stage.press("enter");
    assert!(stage.shows("Stage All"));
    tap(&mut stage, "all/1");
    until_staged(&mut stage, |staged| staged == "README.md");
    // Up from the first file goes to the message.
    stage.press("up");
    stage.write("Say less");
    stage.press("ctrl enter");
    until(&mut stage, |stage| {
        stage.git(&["log", "-1", "--format=%s"]) == "Say less"
    });
    until(&mut stage, |stage| {
        stage.shows("Say less") && !stage.shows("Stage All")
    });
}

#[test]
fn the_last_commit_is_amended() {
    let mut stage = changes(demo::changed);
    let before = stage.git(&["rev-list", "--count", "HEAD"]);
    tap(&mut stage, "amend");
    until(&mut stage, |stage| {
        stage.shows("Read when the ships are due")
    });
    tap(&mut stage, "commit");
    until(&mut stage, |stage| staged(stage).is_empty());
    assert_eq!(stage.git(&["rev-list", "--count", "HEAD"]), before);
    assert!(
        stage
            .git(&["show", "--name-only", "--format="])
            .contains("watch.md")
    );
}

#[test]
fn a_message_is_kept_while_the_page_is_closed() {
    let mut stage = changes(demo::changed);
    stage.press("home");
    stage.press("up");
    stage.write("Half a");
    stage.press("escape");
    stage.run(Command::GitChanges);
    assert!(!stage.shows("Half a"));
    stage.run(Command::GitChanges);
    assert!(stage.shows("Half a"));
}

#[test]
fn nothing_is_committed_without_words_or_files() {
    let mut stage = changes(demo::changed);
    let before = stage.git(&["rev-parse", "HEAD"]);
    stage.press("ctrl enter");
    assert_eq!(stage.git(&["rev-parse", "HEAD"]), before);
    assert!(!stage.said().is_empty(), "it says why");
}

#[test]
fn conflicts_are_settled_and_the_merge_goes_on() {
    let mut stage = changes(demo::in_conflict);
    for words in [
        "Merging",
        "1 file in conflict",
        "Conflict 1 of 1",
        "Keep main",
        "Keep fix/lamp",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    assert!(
        !stage.shows("Amend the last commit"),
        "nothing can be committed"
    );
    tap(&mut stage, "keep/0/theirs");
    until(&mut stage, |stage| {
        let text = std::fs::read_to_string(stage.path("harbor/src/lamp.rs")).unwrap();
        text.contains("if self.lit") && !text.contains("<<<<")
    });
    until(&mut stage, |stage| !stage.shows("Conflict 1 of 1"));
    until(&mut stage, |stage| {
        stage.shows("Nothing is left in conflict")
    });
    assert!(stage.shows("Amend the last commit"));
    tap(&mut stage, "Continue");
    until(&mut stage, |stage| !stage.shows("Merging"));
    assert_eq!(
        stage.git(&["log", "-1", "--format=%P"]).split(' ').count(),
        2
    );
}

#[test]
fn a_merge_is_stopped_after_a_question() {
    let mut stage = changes(demo::in_conflict);
    tap(&mut stage, "Stop\u{2026}");
    stage.click("confirm/yes");
    until(&mut stage, |stage| {
        !stage.path("harbor/.git/MERGE_HEAD").exists()
    });
    until(&mut stage, |stage| stage.shows("No changes"));
}

#[test]
fn a_commit_is_left_out_after_a_question() {
    let mut stage = Stage::harbor(demo::in_conflict);
    stage.git(&["merge", "--abort"]);
    let tools = stage.app().engines.around.tools.clone();
    // It stops at a conflict, which git calls a failure.
    drop(demo::git(
        &tools,
        &stage.path("harbor"),
        &["rebase", "fix/lamp"],
        "",
    ));
    let is_rebasing = |stage: &Stage| {
        let git = stage.path("harbor/.git");
        git.join("rebase-merge").exists() || git.join("rebase-apply").exists()
    };
    assert!(is_rebasing(&stage));
    let at = |stage: &Stage| std::fs::read_to_string(stage.path("harbor/.git/rebase-merge/msgnum"));
    let before = at(&stage).unwrap();
    stage.run(Command::GitChanges);
    until(&mut stage, |stage| stage.shows("Skip"));
    tap(&mut stage, "Skip\u{2026}");
    assert!(stage.shows("Skip this commit?"));
    stage.click("confirm/no");
    assert_eq!(at(&stage).unwrap(), before);
    tap(&mut stage, "Skip\u{2026}");
    stage.click("confirm/yes");
    until(&mut stage, |stage| at(stage).ok().as_ref() != Some(&before));
}

#[test]
fn stopping_at_conflicts_leads_to_the_changes() {
    let mut stage = Stage::harbor(demo::in_conflict);
    stage.app().pages.fills = true;
    stage.git(&["merge", "--abort"]);
    until(&mut stage, |stage| {
        stage
            .app()
            .tab()
            .status()
            .is_some_and(|it| it.counts().paths == 0)
    });
    stage.run(Command::GitBranches);
    stage.write("fix");
    from_menu(&mut stage, "Merge into main");
    until(&mut stage, |stage| stage.shows("Conflict 1 of 1"));
}

#[test]
fn a_clean_work_tree_says_so_and_follows_the_files() {
    let mut stage = changes(demo::clean);
    assert!(stage.shows("No changes"));
    stage.write_file("new.txt", "new\n");
    until(&mut stage, |stage| stage.shows("new.txt"));
}

#[test]
fn lines_are_picked_with_the_keyboard() {
    let mut stage = changes(demo::changed);
    go_down_to(&mut stage, "src/main.rs");
    stage.press("enter");
    let cached = |stage: &Stage| stage.git(&["diff", "--cached", "-U0", "src/main.rs"]);
    stage.press("down");
    stage.press("down");
    stage.press("shift down");
    assert!(stage.shows("Stage 2 Lines"));
    stage.press("space");
    assert!(stage.shows("Stage 1 Line"), "space lets go of one");
    stage.press("enter");
    until(&mut stage, |stage| cached(stage).contains("for _ in 0..3"));
    assert!(!cached(&stage).contains("-    lamp.turn"));
}

#[test]
fn a_hook_of_the_repository_is_asked_about_once() {
    let mut stage = changes(demo::changed);
    let hooks = stage.path("harbor/.git/hooks");
    maia_testkit::script(
        &hooks,
        "pre-commit",
        "echo ran >> \"$(git rev-parse --git-dir)/ran\"",
    );
    let count = |stage: &Stage| stage.git(&["rev-list", "--count", "HEAD"]);
    let before = count(&stage);
    let commit = |stage: &mut Stage| {
        stage.press("home");
        stage.press("up");
        stage.write("One more");
        stage.press("ctrl enter");
    };
    commit(&mut stage);
    until(&mut stage, |stage| {
        stage.shows("Run this repository's own programs?")
    });
    assert!(stage.shows("a hook of this repository"));
    stage.click("refusal/no");
    assert_eq!(count(&stage), before);
    assert!(!stage.is("harbor/.git/ran"));
    stage.press("ctrl enter");
    until(&mut stage, |stage| stage.shows("Run Them"));
    stage.click("refusal/run");
    until(&mut stage, |stage| count(stage) != before);
    assert!(stage.is("harbor/.git/ran"));
    // The next commit does not ask again.
    let before = count(&stage);
    stage.write_file("README.md", "# Harbor\n");
    stage.git(&["add", "README.md"]);
    until_staged(&mut stage, |staged| staged == "README.md");
    commit(&mut stage);
    until(&mut stage, |stage| count(stage) != before);
    // Unless it is another one by then.
    until(&mut stage, |stage| !stage.shows("README.md"));
    let before = count(&stage);
    maia_testkit::script(
        &hooks,
        "pre-commit",
        "echo other >> \"$(git rev-parse --git-dir)/other\"",
    );
    stage.write_file("README.md", "# The harbor\n");
    stage.git(&["add", "README.md"]);
    until_staged(&mut stage, |staged| staged == "README.md");
    commit(&mut stage);
    until(&mut stage, |stage| {
        stage.shows("pre-commit, a hook of this repository. It changed since you agreed to it")
    });
    assert!(count(&stage) == before && !stage.is("harbor/.git/other"));
    stage.click("refusal/run");
    until(&mut stage, |stage| count(stage) != before);
}

#[test]
fn tab_goes_through_the_message_to_its_button() {
    fn focused(stage: &Stage) -> String {
        let all = stage.window.elements().into_iter();
        all.filter(|el| el.focused)
            .filter_map(|el| el.key)
            .collect()
    }
    let mut stage = changes(demo::changed);
    stage.press("home");
    stage.press("up");
    stage.write("Say more");
    for ending in ["/body", "/amend", "/commit"] {
        stage.press("tab");
        let now = focused(&stage);
        assert!(now.ends_with(ending), "{now} is not {ending}");
    }
    stage.press("shift tab");
    assert!(focused(&stage).ends_with("/amend"));
    // Back to the files, and the page stays.
    stage.press("escape");
    assert_eq!(focused(&stage), "");
    for key in ["up", "tab", "tab"] {
        stage.press(key);
    }
    assert!(focused(&stage).ends_with("/amend"));
    // Space is for them from here on.
    stage.press("down");
    assert_eq!(focused(&stage), "");
}

#[test]
fn letters_and_a_commit_without_words_lead_to_the_summary() {
    let mut stage = changes(demo::changed);
    stage.press("ctrl enter");
    assert!(stage.says("Write a summary first"));
    stage.write("Say");
    stage.press("escape");
    stage.write(" more");
    assert!(stage.shows("Saymore"), "the space was for the file");
}

#[test]
fn a_lock_that_was_left_is_shown_and_can_be_looked_at() {
    let mut stage = changes(demo::clean);
    assert!(stage.shows("No changes"));
    let path = stage.path("harbor/.git/index.lock");
    let lock = std::fs::File::create(&path).unwrap();
    let day = std::time::Duration::from_hours(24);
    lock.set_modified(std::time::SystemTime::now() - day)
        .unwrap();
    until(&mut stage, |stage| stage.shows("is from 1 day ago"));
    tap(&mut stage, "lock");
    until(&mut stage, |stage| stage.chosen() == ["index.lock"]);
    assert!(path.exists(), "it is the person who deletes it");
}
